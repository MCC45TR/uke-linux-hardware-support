// SPDX-License-Identifier: GPL-2.0-or-later

#include "uke-kwin-static-pointer/src/lib.rs.h"

#include <core/output.h>
#include <core/session.h>
#include <input.h>
#include <input_event.h>
#include <main.h>
#include <plugin.h>
#include <pluginmanager.h>
#include <wayland_server.h>
#include <workspace.h>

#include <KConfigGroup>
#include <QDBusConnectionInterface>
#include <QDBusContext>
#include <QDBusMessage>
#include <QDBusReply>
#include <QDBusServiceWatcher>
#include <QPointer>
#include <QTimer>

#include <chrono>
#include <vector>

namespace {
constexpr auto path = "/org/uke/PlasmaKeyboardRust/StaticPointer1";
constexpr auto pluginId = "uke_static_pointer";

rust::Str view(const QByteArray &bytes)
{
    return {bytes.constData(), static_cast<std::size_t>(bytes.size())};
}

rust::String owned(const QByteArray &bytes)
{
    return {bytes.constData(), static_cast<std::size_t>(bytes.size())};
}

std::vector<UkeStaticPointer::Output> outputSnapshot()
{
    std::vector<UkeStaticPointer::Output> result;
    for (auto *output : KWin::workspace()->outputs()) {
        const auto geometry = output->geometry();
        if (output->isPlaceholder() || geometry.isEmpty()) {
            continue;
        }
        result.push_back({
            owned(output->name().toUtf8()),
            owned(output->uuid().toUtf8()),
            output->isInternal(),
            geometry.x(), geometry.y(),
            static_cast<std::uint32_t>(geometry.width()),
            static_cast<std::uint32_t>(geometry.height()),
        });
    }
    return result;
}

bool sessionActive()
{
    return KWin::kwinApp()->session()->isActive() && !KWin::waylandServer()->isScreenLocked();
}

class StaticPointer final : public KWin::Plugin, protected QDBusContext, public KWin::InputEventFilter
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.uke.PlasmaKeyboardRust.StaticPointer1")

public:
    StaticPointer()
        : InputEventFilter(KWin::InputFilterOrder::ScreenEdge)
        , state(UkeStaticPointer::new_boundary())
        , ownerWatcher(this)
    {
        ownerWatcher.setConnection(QDBusConnection::sessionBus());
        ownerWatcher.setWatchMode(QDBusServiceWatcher::WatchForUnregistration);
        connect(&ownerWatcher, &QDBusServiceWatcher::serviceUnregistered, this, [this](const QString &name) {
            if (state->owner() == view(name.toUtf8())) {
                revoke();
            }
        });
        connect(KWin::waylandServer(), &KWin::WaylandServer::lockStateChanged, this, [this] {
            if (!sessionActive()) {
                revoke();
            }
        });
        auto *session = KWin::kwinApp()->session();
        connect(session, &KWin::Session::aboutToSleep, this, &StaticPointer::revoke);
        connect(session, &KWin::Session::activeChanged, this, [this](bool active) {
            if (!active) {
                revoke();
            }
        });
        connect(KWin::workspace(), &KWin::Workspace::outputsChanged, this, [this] {
            if (!state->owner().empty()) {
                const auto outputs = outputSnapshot();
                if (!state->refresh({outputs.data(), outputs.size()})) {
                    revoke();
                }
            }
        });
    }

    ~StaticPointer() override
    {
        releaseBoundary();
        if (registered) {
            QDBusConnection::sessionBus().unregisterObject(QString::fromLatin1(path));
        }
    }

    bool registerOnBus()
    {
        registered = QDBusConnection::sessionBus().registerObject(
            QString::fromLatin1(path), this,
            QDBusConnection::ExportAllSlots | QDBusConnection::ExportAllSignals);
        if (registered) {
            unloadWhenIdle(std::chrono::seconds(3));
        }
        return registered;
    }

    bool pointerMotion(KWin::PointerMotionEvent *event) override
    {
        if (!sessionActive()) {
            revoke();
            return false;
        }
        // KWin drains a warp requested during motion before processing the next button event.
        return !event->warp && project(event->position);
    }

public Q_SLOTS:
    bool Acquire(const QString &tablet, const QString &external)
    {
        if (!calledFromDBus()) {
            return false;
        }
        const QString sender = message().service();
        const auto bus = QDBusConnection::sessionBus();
        const QDBusReply<uint> pid = bus.interface()->servicePid(sender);
        const KConfigGroup wayland(KWin::kwinApp()->config(), QStringLiteral("Wayland"));
        const auto selected = wayland.readEntry("InputMethod", QString()).toUtf8();
        const auto outputs = outputSnapshot();
        if (!pid.isValid() || !state->acquire(view(sender.toUtf8()), pid.value(), view(selected), sessionActive(),
                                              view(tablet.toUtf8()), view(external.toUtf8()),
                                              {outputs.data(), outputs.size()})) {
            return false;
        }
        ownerWatcher.addWatchedService(sender);
        KWin::input()->installInputEventFilter(this);
        project(KWin::input()->globalPointer());
        const auto position = KWin::input()->globalPointer();
        if (!bus.interface()->isServiceRegistered(sender).value()
            || state->project(position.x(), position.y()).moved) {
            revoke();
            return false;
        }
        return true;
    }

    bool Release()
    {
        if (!calledFromDBus() || state->owner() != view(message().service().toUtf8())) {
            return false;
        }
        revoke();
        return true;
    }

Q_SIGNALS:
    void Revoked();

private:
    bool project(const QPointF &position)
    {
        const auto result = state->project(position.x(), position.y());
        if (result.moved) {
            KWin::input()->warpPointer(QPointF(result.x, result.y));
        }
        return result.moved;
    }

    void revoke()
    {
        if (!releaseBoundary()) {
            return;
        }
        unloadWhenIdle(std::chrono::milliseconds::zero());
    }

    void unloadWhenIdle(std::chrono::milliseconds delay)
    {
        auto *manager = KWin::kwinApp()->pluginManager();
        // Leave input dispatch and D-Bus invocation before KWin destroys the plugin.
        QTimer::singleShot(delay, manager, [plugin = QPointer(this), manager] {
            if (plugin && plugin->state->owner().empty()) {
                manager->unloadPlugin(QString::fromLatin1(pluginId));
            }
        });
    }

    bool releaseBoundary()
    {
        const auto owner = state->owner();
        const QString watched = QString::fromUtf8(owner.data(), owner.size());
        if (state->revoke()) {
            KWin::input()->uninstallInputEventFilter(this);
            ownerWatcher.removeWatchedService(watched);
            Q_EMIT Revoked();
            return true;
        }
        return false;
    }

    rust::Box<UkeStaticPointer::Boundary> state;
    QDBusServiceWatcher ownerWatcher;
    bool registered = false;
};
}

class StaticPointerFactory final : public KWin::PluginFactory
{
    Q_OBJECT
    Q_PLUGIN_METADATA(IID PluginFactory_iid FILE "metadata.json")
    Q_INTERFACES(KWin::PluginFactory)

public:
    std::unique_ptr<KWin::Plugin> create() const override
    {
        if (!KWin::workspace() || !KWin::waylandServer() || !KWin::kwinApp()->session()) {
            return {};
        }
        auto plugin = std::make_unique<StaticPointer>();
        if (!plugin->registerOnBus()) {
            return {};
        }
        return plugin;
    }
};

#include "qt-adapter.moc"
