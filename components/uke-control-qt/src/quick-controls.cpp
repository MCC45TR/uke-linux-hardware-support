// SPDX-License-Identifier: MIT
#include "native.hpp"
#include <QDBusConnection>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QJsonDocument>
#include <QJsonObject>
#include <QProcess>
#include <QQmlExtensionPlugin>
#include <qqml.h>
#include <QSocketNotifier>
#include <QTimer>
#include <memory>

// A full representation owns one instance. Closing it releases the listeners,
// notifier descriptors and cancellable workers, including on desktop removal.
class QuickControls : public QObject {
    Q_OBJECT
    Q_PROPERTY(int brightness READ get_brightness NOTIFY changed)
    Q_PROPERTY(int percentage READ get_percentage NOTIFY changed)
    Q_PROPERTY(int batteryState READ get_batteryState NOTIFY changed)
    Q_PROPERTY(int lid READ get_lid NOTIFY changed)
    Q_PROPERTY(QVariantMap panel READ get_panel NOTIFY changed)
    Q_PROPERTY(QVariantMap torch READ get_torch NOTIFY changed)
    Q_PROPERTY(bool displayBusy READ displayBusy NOTIFY changed)
    Q_PROPERTY(bool torchBusy READ torchBusy NOTIFY changed)
    Q_PROPERTY(bool failed READ get_failed NOTIFY changed)

    int brightness = -1, percentage = -1, batteryState = 0, lid = -1;
    QVariantMap panel, torch;
    bool failed = false, readingTorch = false;
    quint64 revision = 0;
    std::unique_ptr<UkeQtBrightness, decltype(&uke_qt_brightness_drop)> screen{nullptr, uke_qt_brightness_drop};
    std::unique_ptr<UkeQtSettingJob, decltype(&uke_qt_setting_action_drop)> setting{nullptr, uke_qt_setting_action_drop};
    std::unique_ptr<UkeQtFlashlightJob, decltype(&uke_qt_flashlight_drop)> light{nullptr, uke_qt_flashlight_drop};
    std::unique_ptr<QSocketNotifier> screenEvents;
    QProcess *query = nullptr;
    QTimer torchCheck;
    static constexpr auto upower = "org.freedesktop.UPower";
    static constexpr auto properties = "org.freedesktop.DBus.Properties";
    static constexpr auto batteryPath = "/org/freedesktop/UPower/devices/DisplayDevice";
    static constexpr auto lidPath = "/org/freedesktop/UPower";
    int powerGeneration[2] = {};

    void readPower(bool battery) {
        const int generation = ++powerGeneration[battery];
        auto call = QDBusMessage::createMethodCall(upower, battery ? batteryPath : lidPath, properties, "GetAll");
        call << QString(battery ? "org.freedesktop.UPower.Device" : upower);
        auto *watcher = new QDBusPendingCallWatcher(QDBusConnection::systemBus().asyncCall(call, 3000), this);
        connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, battery, generation, watcher] {
            QDBusPendingReply<QVariantMap> reply = *watcher;
            watcher->deleteLater();
            if (powerGeneration[battery] != generation) return;
            const auto values = reply.isValid() ? reply.value() : QVariantMap{};
            if (battery) {
                bool ok = false;
                const double value = values.value("Percentage").toDouble(&ok);
                percentage = ok && value >= 0 && value <= 100 && values.value("IsPresent").toBool()
                             ? qRound(value) : -1;
                batteryState = values.value("State").toInt();
            } else {
                lid = values.value("LidIsPresent").toBool() && values.contains("LidIsClosed")
                      ? int(values.value("LidIsClosed").toBool()) : -1;
            }
            emit changed();
        });
    }

    void readPanel() {
        if (displayBusy()) return;
        auto *process = query = new QProcess;
        process->setStandardErrorFile(QProcess::nullDevice());
        auto finish = [this, process](bool success) {
            if (query != process) return;
            query = nullptr;
            const auto data = process->readAllStandardOutput();
            const auto object = success && data.size() <= 65536 ? QJsonDocument::fromJson(data).object() : QJsonObject{};
            panel.clear();
            if (object["schema"] == "org.uke.control.plasma.v1") {
                if (!object["output"].toString().isEmpty()) panel = object.toVariantMap();
            } else {
                failed = true;
            }
            emit changed();
        };
        connect(process, &QProcess::finished, this, [finish](int code, QProcess::ExitStatus status) {
            finish(code == 0 && status == QProcess::NormalExit);
        });
        connect(process, &QProcess::errorOccurred, this, [finish](QProcess::ProcessError error) {
            if (error == QProcess::FailedToStart) finish(false);
        });
        connect(process, &QProcess::stateChanged, process, [process](QProcess::ProcessState state) {
            if (state == QProcess::NotRunning) process->deleteLater();
        });
        QTimer::singleShot(6000, process, &QProcess::kill);
        process->start("/usr/bin/uke-control", {"--json", "desktop", "plasma"});
        emit changed();
    }

    void acceptTorch(const QByteArray &report) {
        const auto state = uke_qt_flashlight_state(report.constData(), false);
        torch = {{"available", state.available}, {"on", state.on}, {"level", state.level}, {"step", state.step}};
        // The broker has no change signal. Only recheck an illuminated torch.
        if (state.on) torchCheck.start();
        else torchCheck.stop();
        emit changed();
    }
    void readTorch() {
        if (torchBusy()) return;
        readingTorch = true;
        auto call = QDBusMessage::createMethodCall("org.senemos.Uke.Torch", "/org/senemos/Uke/Torch",
                                                   "org.senemos.Uke.Torch1", "Status");
        auto *watcher = new QDBusPendingCallWatcher(QDBusConnection::systemBus().asyncCall(call, 3000), this);
        connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, watcher] {
            QDBusPendingReply<QString> reply = *watcher;
            watcher->deleteLater();
            readingTorch = false;
            if (!reply.isValid()) failed = true;
            acceptTorch(reply.isValid() ? reply.value().toUtf8() : QByteArray{});
        });
    }
signals:
    void changed();
private slots:
    void batteryChanged(const QString &, const QVariantMap &values, const QStringList &invalid) {
        for (const auto *key : {"Percentage", "State", "IsPresent"})
            if (values.contains(key) || invalid.contains(key)) { readPower(true); break; }
    }
    void lidChanged(const QString &, const QVariantMap &values, const QStringList &invalid) {
        for (const auto *key : {"LidIsPresent", "LidIsClosed"})
            if (values.contains(key) || invalid.contains(key)) { readPower(false); break; }
    }
public:
    int get_brightness() const { return brightness; }
    int get_percentage() const { return percentage; }
    int get_batteryState() const { return batteryState; }
    int get_lid() const { return lid; }
    QVariantMap get_panel() const { return panel; }
    QVariantMap get_torch() const { return torch; }
    bool get_failed() const { return failed; }
    QuickControls() {
        auto bus = QDBusConnection::systemBus();
        bus.connect(upower, batteryPath, properties, "PropertiesChanged", this,
                    SLOT(batteryChanged(QString,QVariantMap,QStringList)));
        bus.connect(upower, lidPath, properties, "PropertiesChanged", this,
                    SLOT(lidChanged(QString,QVariantMap,QStringList)));
        torchCheck.setSingleShot(true);
        torchCheck.setInterval(3000);
        connect(&torchCheck, &QTimer::timeout, this, &QuickControls::readTorch);
        refresh();
    }
    ~QuickControls() override {
        if (query) {
            query->disconnect(this);
            query->kill();
        }
    }
    bool displayBusy() const { return query || setting; }
    bool torchBusy() const { return readingTorch || light; }

    Q_INVOKABLE void refresh() {
        if (displayBusy() || torchBusy()) return;
        failed = false;
        readPanel();
        readPower(true);
        readPower(false);
        readTorch();
        screenEvents.reset();
        brightness = -1;
        screen.reset(uke_qt_brightness_start());
        if (screen) {
            screenEvents = std::make_unique<QSocketNotifier>(uke_qt_brightness_fd(screen.get()), QSocketNotifier::Read);
            connect(screenEvents.get(), &QSocketNotifier::activated, this, [this] {
                const auto event = uke_qt_brightness_take(screen.get());
                if (event.kind == UkeQtBrightnessPending) return;
                if (event.kind == UkeQtBrightnessState) {
                    brightness = event.percent;
                    revision = event.revision;
                } else failed = true;
                emit changed();
            });
        }
        emit changed();
    }
    Q_INVOKABLE void setBrightness(int value) {
        if (screen && brightness >= 0 && value >= 1 && value <= 100)
            uke_qt_brightness_set(screen.get(), revision, value);
    }
    Q_INVOKABLE void preference(const QString &id, const QString &choice) {
        const auto name = id.toUtf8(), value = choice.toUtf8();
        if (displayBusy() || panel.isEmpty()) return;
        if (name == "desktop.brightness" && panel.value("automatic_brightness").typeId() != QMetaType::Bool) return;
        if (name == "desktop.rotation" && (panel.value("rotation").typeId() != QMetaType::Bool ||
            (value == "tablet" && !panel.value("tablet_rotation_supported").toBool()))) return;
        const auto launch = uke_qt_desktop_preference_start(
            reinterpret_cast<const uint8_t *>(name.constData()), name.size(),
            reinterpret_cast<const uint8_t *>(value.constData()), value.size());
        setting.reset(launch.job);
        failed = !setting;
        if (setting) {
            auto *notify = new QSocketNotifier(uke_qt_setting_action_fd(setting.get()), QSocketNotifier::Read, this);
            connect(notify, &QSocketNotifier::activated, this, [this, notify] {
                const auto result = uke_qt_setting_action_take(setting.get());
                if (result == UkeQtSettingPending) return;
                notify->setEnabled(false);
                notify->deleteLater();
                setting.reset();
                failed = result != UkeQtSettingConfirmed;
                readPanel();
            });
        }
        emit changed();
    }
    Q_INVOKABLE void flashlight(int level) {
        if (torchBusy() || !torch.value("available").toBool()) return;
        if (level != 0 && level != 1 && ((level != 50 && level != 100) || torch.value("step") != 50)) return;
        torchCheck.stop();
        light.reset(uke_qt_flashlight_start(level > 1, level));
        failed = !light;
        if (light) {
            auto *notify = new QSocketNotifier(uke_qt_flashlight_fd(light.get()), QSocketNotifier::Read, this);
            connect(notify, &QSocketNotifier::activated, this, [this, notify] {
                auto reply = uke_qt_flashlight_take(light.get());
                if (reply.status == UkeQtFlashlightPending) return;
                notify->setEnabled(false);
                notify->deleteLater();
                light.reset();
                failed = reply.status != UkeQtFlashlightConfirmed;
                if (!failed) acceptTorch(QByteArray(reply.report));
                else readTorch();
                uke_qt_text_drop(reply.report);
                emit changed();
            });
        } else readTorch();
        emit changed();
    }
    Q_INVOKABLE bool open(const QString &topic) {
        if (!QStringList{"", "charging", "display", "usb", "led"}.contains(topic)) return false;
        const bool started = QProcess::startDetached("/usr/bin/uke-control-qt",
            topic.isEmpty() ? QStringList{} : QStringList{"--topic", topic});
        if (!started) { failed = true; emit changed(); }
        return started;
    }
};

class QuickControlsPlugin : public QQmlExtensionPlugin {
    Q_OBJECT
    Q_PLUGIN_METADATA(IID QQmlExtensionInterface_iid)
public:
    void registerTypes(const char *uri) override {
        qmlRegisterType<QuickControls>(uri, 1, 0, "QuickControls");
    }
};
#include "quick-controls.moc"
