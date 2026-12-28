// SPDX-License-Identifier: MIT
#include <QApplication>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusServiceWatcher>
#include <QFile>
#include <QIcon>
#include <QQmlApplicationEngine>
#include <QSettings>
#include <cstdio>

namespace {
constexpr auto provider = "org.uke.PlasmaKeyboardRust";
constexpr auto providerPath = "/org/uke/PlasmaKeyboardRust";
constexpr auto service = "org.uke.KeyboardSettings";
constexpr auto path = "/org/uke/KeyboardSettings";

QDBusMessage panelCall(const QString &method)
{
    auto message = QDBusMessage::createMethodCall(provider, providerPath, provider, method);
    message.setAutoStartService(false);
    return message;
}
}

class Settings : public QObject
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.uke.KeyboardSettings")
    Q_PROPERTY(bool supportsGrip READ supportsGrip CONSTANT)

public:
    Settings()
    {
        auto bus = QDBusConnection::sessionBus();
        bus.connect(provider, providerPath, provider, "SettingsState", this,
                    SIGNAL(panelState(bool,bool,int,bool,int,int,bool)));
        auto *watcher = new QDBusServiceWatcher(provider, bus, QDBusServiceWatcher::WatchForOwnerChange, this);
        connect(watcher, &QDBusServiceWatcher::serviceOwnerChanged, this,
                [this](const QString &, const QString &, const QString &owner) {
                    Q_EMIT panelState(false, false, 0, false, 0, 0, false);
                    if (!owner.isEmpty())
                        refresh();
                });
    }

    bool supportsGrip() const
    {
        QFile compatible(QStringLiteral("/sys/firmware/devicetree/base/compatible"));
        return compatible.open(QIODevice::ReadOnly)
            && compatible.read(4096).split('\0').contains("xiaomi,uke");
    }

    Q_INVOKABLE void refresh()
    {
        QDBusConnection::sessionBus().call(panelCall("ReloadPreferences"), QDBus::NoBlock);
    }

    Q_INVOKABLE void requestStatic()
    {
        auto *pending = new QDBusPendingCallWatcher(
            QDBusConnection::sessionBus().asyncCall(panelCall("RequestStatic")), this);
        connect(pending, &QDBusPendingCallWatcher::finished, this, [this, pending] {
            const QDBusPendingReply<bool> reply = *pending;
            if (reply.isError() || !reply.value())
                Q_EMIT requestFailed();
            pending->deleteLater();
        });
    }

    Q_INVOKABLE QVariantMap read(bool desktop) const
    {
        QSettings config("Uke", "Uke Plasma Keyboard");
        config.sync();
        config.beginGroup(desktop ? "PCKeyboard" : "Appearance");
        QVariantMap result;
        for (const auto &key : config.childKeys())
            result.insert(key, config.value(key));
        return result;
    }

    // Exposed to this application's QML only. Never export writes on D-Bus.
    Q_INVOKABLE bool save(bool desktop, const QVariantMap &changes)
    {
        QSettings config("Uke", "Uke Plasma Keyboard");
        if (!config.isWritable())
            return false;
        config.beginGroup(desktop ? "PCKeyboard" : "Appearance");
        for (auto it = changes.cbegin(); it != changes.cend(); ++it)
            config.setValue(it.key(), it.value());
        config.sync();
        if (config.status() != QSettings::NoError)
            return false;
        refresh();
        return true;
    }

public Q_SLOTS:
    void Open(const QString &section) { Q_EMIT activated(section); }

Q_SIGNALS:
    void activated(const QString &section);
    void panelState(bool available, bool active, int light, bool failed, int mask, int rate, bool speaker);
    void requestFailed();
};

int main(int argc, char **argv)
{
    if (argc == 2 && QByteArray(argv[1]) == "--version") {
        std::puts("uke-keyboard-settings " UKE_VERSION);
        return 0;
    }
    QApplication app(argc, argv);
    app.setApplicationName("uke-keyboard-settings");
    app.setApplicationVersion(UKE_VERSION);
    app.setOrganizationName("Uke");
    app.setDesktopFileName(service);
    app.setWindowIcon(QIcon::fromTheme("input-keyboard"));

    Settings backend;
    auto bus = QDBusConnection::sessionBus();
    if (bus.isConnected()) {
        if (!bus.registerObject(path, &backend, QDBusConnection::ExportAllSlots))
            return 1;
        if (!bus.registerService(service)) {
            auto open = QDBusMessage::createMethodCall(service, path, service, "Open");
            open << QString();
            return bus.call(open, QDBus::Block, 3000).type() == QDBusMessage::ReplyMessage ? 0 : 1;
        }
    }
    QQmlApplicationEngine engine;
    engine.setInitialProperties({{"backend", QVariant::fromValue(&backend)}});
    engine.load(QUrl::fromLocalFile(UKE_QML_DIR "/KeyboardSettings.qml"));
    if (engine.rootObjects().isEmpty())
        return 1;
    return app.exec();
}

#include "main.moc"
