// SPDX-License-Identifier: MIT
#include "native.hpp"
#include "panel-vrr.hpp"
#include "miracast-discovery.hpp"
#include "usb-session.hpp"
#include <KIconLoader>
#include <QPointer>
#include <QQuickItem>
#include <QDBusConnection>
#include <QDBusMetaType>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusServiceWatcher>
#include <QDateTime>
#include <QDir>
#include <QGuiApplication>
#include <QScreen>
#include <QSettings>
#include <QUrl>
#include <QFile>
#include <QFileSystemWatcher>
#include <QJsonDocument>
#include <QJsonObject>
#include <QProcess>
#include <QQmlExtensionPlugin>
#include <qqml.h>
#include <QSocketNotifier>
#include <QTimer>
#include <memory>

using Interfaces = QMap<QString, QVariantMap>;
using Devices = QMap<QDBusObjectPath, Interfaces>;

// Created on expansion. A pending authorized change keeps the instance alive
// until readback, even if the popup loses focus.
class QuickControls : public QObject {
    Q_OBJECT
    Q_PROPERTY(QObject *usbSession READ usbSession CONSTANT)
    UsbSessionModel usbSession_;

    Q_PROPERTY(QVariantMap options READ get_options NOTIFY optionsChanged)
    Q_PROPERTY(QVariantMap sessionState READ get_session NOTIFY changed)
    Q_PROPERTY(bool sessionBusy READ sessionBusy NOTIFY changed)
    Q_PROPERTY(bool locked READ get_locked NOTIFY changed)
    Q_PROPERTY(QVariantMap cast READ get_cast NOTIFY castChanged)
    Q_PROPERTY(QVariantMap panel READ get_panel NOTIFY changed)
    Q_PROPERTY(QVariantMap torch READ get_torch NOTIFY torchChanged)
    Q_PROPERTY(QVariantMap charge READ get_charge NOTIFY chargeChanged)
    Q_PROPERTY(QString chargeMode READ chargeMode NOTIFY chargeModeChanged)
    Q_PROPERTY(int usb READ get_usb NOTIFY changed)
    Q_PROPERTY(int pen READ get_pen NOTIFY accessoriesChanged)
    Q_PROPERTY(bool keyboard READ get_keyboard NOTIFY accessoriesChanged)
    Q_PROPERTY(bool applying READ applying NOTIFY changed)
    Q_PROPERTY(bool displayBusy READ displayBusy NOTIFY changed)
    Q_PROPERTY(bool torchBusy READ torchBusy NOTIFY changed)
    Q_PROPERTY(bool failed READ get_failed NOTIFY changed)
    Q_PROPERTY(bool usbBlocked READ get_usbBlocked NOTIFY changed)

    QVariantMap panel, torch, charge;
    QVariantMap options, sessionState;
    bool refreshAgain = false, changingVrr = false;
    uq::MiracastDiscovery cast;
    enum class Update { Panel, Profile, Balance, Charge, Options, Session };
    std::unique_ptr<UkeQtKernelRead, decltype(&uke_qt_kernel_read_drop)> session{nullptr, uke_qt_kernel_read_drop};
    QString usbBits;
    bool failed = false, readingTorch = false, usbBlocked = false;
    bool keyboard = false, writingUsb = false;
    int pen = -2; // -2 disconnected, -1 connected without a battery report
    QFileSystemWatcher inputs;
    QTimer penUpdate, torchCheck;
    QTimer cableUpdate, screens;
    bool requestingKeyboard = false;
    QProcess *alarmJob = nullptr;
    void readAlarm() {
        if (alarmJob || !sessionState.value("night").toBool()) return;
        auto *job = alarmJob = new QProcess(this);
        job->setStandardInputFile(QProcess::nullDevice());
        job->setStandardErrorFile(QProcess::nullDevice());
        connect(job, &QProcess::stateChanged, this, [this, job](QProcess::ProcessState state) {
            if (state != QProcess::NotRunning) return;
            const auto data = QJsonDocument::fromJson(job->readAllStandardOutput()).object();
            job->deleteLater();
            alarmJob = nullptr;
            const auto seconds = data["unix"].toInteger() - QDateTime::currentSecsSinceEpoch();
            if (seconds > 0 && seconds <= 43200) sessionState["alarm"] = data["time"].toString();
            emit changed();
        });
        QTimer::singleShot(2500, job, &QProcess::kill);
        job->start("/usr/bin/ukectl", {"--json", "charge", "next-alarm"});
    }
    quint64 penGeneration = 0, torchGeneration = 0;
    std::unique_ptr<UkeQtKernelRead, decltype(&uke_qt_kernel_read_drop)> limits{nullptr, uke_qt_kernel_read_drop};
    std::unique_ptr<UkeQtSettingJob, decltype(&uke_qt_setting_action_drop)> setting{nullptr, uke_qt_setting_action_drop};
    std::unique_ptr<UkeQtFlashlightJob, decltype(&uke_qt_flashlight_drop)> light{nullptr, uke_qt_flashlight_drop};
    QProcess *query = nullptr, *usbJob = nullptr;

    void readOptions() {
        options.clear();
        const int wet = uke_qt_wet_touch_filter_value();
        if (wet >= 0) options["wet"] = wet == 1;
        std::unique_ptr<char, decltype(&uke_qt_text_drop)> policy(uke_qt_hardware_policies(false), uke_qt_text_drop);
        if (policy) {
            const auto values = QJsonDocument::fromJson(policy.get()).object();
            if (values["cpuAvailable"].toBool() && values["cpuEnabled"].isBool())
                options["sleep"] = values["cpuEnabled"].toBool();
        }
        QFile floor("/sys/class/misc/uke-keyboard-panel/vrr_floor");
        if (uke_qt_display_live_vrr() && floor.open(QIODevice::ReadOnly)) {
            const auto fields = floor.read(32).trimmed().split(' ');
            if (fields.size() == 2) {
                const int current = fields[0].toInt(), maximum = fields[1].toInt();
                if (current >= 30 && current <= maximum && maximum < 144) {
                    options["floor"] = current;
                    options["maximum"] = maximum;
                }
            }
        }
        emit optionsChanged();
    }
    void readSession() {
        if (session) { refreshAgain = true; return; }
        session.reset(uke_qt_kernel_read_start(reinterpret_cast<const uint8_t *>("quick-status"), 12));
        if (!session) { sessionState.clear(); emit changed(); return; }
        auto *notify = new QSocketNotifier(uke_qt_kernel_read_fd(session.get()), QSocketNotifier::Read, this);
        connect(notify, &QSocketNotifier::activated, this, [this, notify] {
            const auto observation = uke_qt_kernel_read_take(session.get());
            if (!observation.ready) return;
            notify->setEnabled(false);
            notify->deleteLater();
            const std::unique_ptr<UkeQtKernelReply, decltype(&uke_qt_kernel_reply_drop)> reply(
                observation.reply, uke_qt_kernel_reply_drop);
            session.reset();
            sessionState.clear();
            if (!observation.status && !observation.timedOut && !observation.truncated && observation.length) {
                const auto object = QJsonDocument::fromJson(QByteArray::fromRawData(
                    reinterpret_cast<const char *>(observation.data), observation.length)).object();
                if (object["schema"] == "org.uke.qt.kernel-information.v1") {
                    const auto data = object["data"].toObject();
                    sessionState["restartSession"] = data["restartSession"].toBool();
                    const auto serial = data["serial"].toObject();
                    if (serial["enabled"].isBool()) {
                        sessionState["serial"] = serial["enabled"].toBool();
                        sessionState["ready"] = serial["ready"].toBool();
                        sessionState["owned"] = serial["owned"].toBool();
                    }
                    const auto night = data["night"].toObject();
                    if (night["exit_status"].toInt(-1) == 0 && night["kind"] == "uke_charge_night_schedule" && night["schema_version"].toInt() == 1 &&
                        night["available"].toBool() && night["enabled"].isBool()) {
                        sessionState["night"] = night["enabled"].toBool();
                        sessionState["wake"] = night["wake"].toString();
                        readAlarm();
                    }
                }
            }
            if (refreshAgain) { refreshAgain = false; readSession(); }
            emit changed();
        });
        emit changed();
    }
    static constexpr auto batteryPath = "/org/freedesktop/UPower/devices/battery_qcom_battmgr_bat";
    QString mode;
    quint64 modeRequest = 0;
    void setMode(const QString &value) {
        ++modeRequest;
        if (value == mode) return;
        mode = value;
        emit chargeModeChanged();
    }
    void readMode() {
        auto call = QDBusMessage::createMethodCall("org.freedesktop.UPower", batteryPath,
            "org.freedesktop.DBus.Properties", "Get");
        call << QStringLiteral("org.freedesktop.UPower.Device") << QStringLiteral("UkeChargeMode");
        auto *watch = new QDBusPendingCallWatcher(QDBusConnection::systemBus().asyncCall(call, 3000), this);
        connect(watch, &QDBusPendingCallWatcher::finished, this, [this, watch, request = ++modeRequest] {
            QDBusPendingReply<QDBusVariant> reply = *watch;
            watch->deleteLater();
            if (request == modeRequest)
                setMode(reply.isError() ? QString{} : reply.value().variant().toString());
        });
    }
    void readCharge() {
        limits.reset(uke_qt_kernel_read_start(reinterpret_cast<const uint8_t *>("charging"), 8));
        if (!limits) { charge.clear(); emit chargeChanged(); emit changed(); return; }
        auto *notify = new QSocketNotifier(uke_qt_kernel_read_fd(limits.get()), QSocketNotifier::Read, this);
        connect(notify, &QSocketNotifier::activated, this, [this, notify] {
            const auto observation = uke_qt_kernel_read_take(limits.get());
            if (!observation.ready) return;
            notify->setEnabled(false);
            notify->deleteLater();
            const std::unique_ptr<UkeQtKernelReply, decltype(&uke_qt_kernel_reply_drop)> reply(
                observation.reply, uke_qt_kernel_reply_drop);
            limits.reset();
            charge.clear();
            if (!observation.status && !observation.timedOut && !observation.truncated && observation.length) {
                const auto object = QJsonDocument::fromJson(QByteArray::fromRawData(
                    reinterpret_cast<const char *>(observation.data), observation.length)).object();
                const auto data = object["data"].toObject();
                const auto saved = data["settings"].toObject();
                const int start = saved["reported_start_percent"].toInt(-1);
                const int stop = saved["reported_end_percent"].toInt(-1);
                const bool unset = !start && !stop && saved["reported_enabled"] == QJsonValue(false);
                if (object["schema"] == "org.uke.qt.kernel-information.v1" &&
                    saved["firmware_get_complete"].toBool() && !saved["exit_status"].toInt(-1) &&
                    (unset || validPair(start, stop))) {
                    charge = {{"start", start}, {"stop", stop}, {"unset", unset},
                              {"admitted", data["admission"].toObject()["threshold_admission_ready"].toBool()}};
                }
            }
            emit chargeChanged();
            emit changed();
        });
    }
    static bool validPair(int start, int stop) {
        return start >= 50 && start <= 95 && stop >= 55 && stop <= 100 && start < stop;
    }

    void runUsb(const QString &next = {}) {
        const QString tool = "/usr/libexec/uke-control-qt/usb-protection";
        auto *job = usbJob = new QProcess;
        job->setStandardInputFile(QProcess::nullDevice());
        job->setStandardErrorFile(QProcess::nullDevice());
        auto finish = [this, job, next](int code) {
            if (job != usbJob) return;
            usbJob = nullptr;
            if (!next.isEmpty()) {
                failed = code != 0;
                usbBlocked = code == 75;
                runUsb();
                return;
            }
            writingUsb = false;
            usbBits.clear();
            const auto fields = job->readAllStandardOutput().trimmed().split(' ');
            if (!code && fields.size() == 3 && fields[2] == "1" &&
                QList<QByteArray>{"00","01","10","11"}.contains(fields[0]))
                usbBits = QString::fromLatin1(fields[0]);
            emit changed();
        };
        connect(job, &QProcess::finished, this, [finish](int code, QProcess::ExitStatus status) {
            finish(status == QProcess::NormalExit ? code : 1);
        });
        connect(job, &QProcess::errorOccurred, this, [finish](QProcess::ProcessError error) {
            if (error == QProcess::FailedToStart) finish(1);
        });
        connect(job, &QProcess::stateChanged, job, [job](QProcess::ProcessState state) {
            if (state == QProcess::NotRunning) job->deleteLater();
        });
        QTimer::singleShot(next.isEmpty() ? 5000 : 90000, job, &QProcess::kill);
        if (next.isEmpty()) job->start(tool, {"status"});
        else job->start("/usr/bin/pkexec", {"--disable-internal-agent", "/usr/libexec/uke-control-qt/quick-setting", "usb", usbBits, next});
        emit changed();
    }

    void readKeyboard() {
        // The attachment input device exists even with an empty connector.
        QDir driver("/sys/bus/i2c/drivers/hid-nanosic-uke");
        bool attached = false;
        for (const auto &node : driver.entryList({"*-004c"}, QDir::Dirs)) {
            QFile health(driver.filePath(node + "/bridge_health"));
            if (health.open(QIODevice::ReadOnly) && health.read(512).split('\n').contains("attached=1"))
                attached = true;
        }
        keyboard = attached;
        emit accessoriesChanged();
    }
    void readPen() {
        const auto call = QDBusMessage::createMethodCall("org.bluez", "/", "org.freedesktop.DBus.ObjectManager",
                                                          "GetManagedObjects");
        const auto generation = ++penGeneration;
        auto *watcher = new QDBusPendingCallWatcher(QDBusConnection::systemBus().asyncCall(call, 3000), this);
        connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, watcher, generation] {
            QDBusPendingReply<Devices> reply = *watcher;
            watcher->deleteLater();
            if (generation != penGeneration) return;
            pen = -2;
            if (reply.isValid()) {
                for (const auto &interfaces : reply.value()) {
                    const auto device = interfaces.value("org.bluez.Device1");
                    const auto name = device.value("Name").toString().toLower();
                    if (!device.value("Connected").toBool() ||
                        !QStringList{"poco focus pen", "xiaomi focus pen", "focus pen"}.contains(name)) continue;
                    const int value = interfaces.value("org.bluez.Battery1").value("Percentage", -1).toInt();
                    pen = value >= 0 && value <= 100 ? value : -1;
                    break;
                }
            }
            emit accessoriesChanged();
        });
    }
    // Keep display requests serialized, including the readback after a change.
    template<typename Callback>
    void displayQuery(const QString &program, const QStringList &args, Callback done) {
        auto *process = query = new QProcess;
        process->setStandardInputFile(QProcess::nullDevice());
        process->setStandardErrorFile(QProcess::nullDevice());
        auto finish = [this, process, done](bool success) {
            if (query != process) return;
            query = nullptr;
            const auto data = process->readAllStandardOutput();
            done(success && data.size() <= 256 * 1024, data);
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
        process->start(program, args);
        emit changed();
    }

    const QStringList brightnessProfiles{"dim", "normal", "bright"};

    void readBrightnessProfile() {
        displayQuery("/usr/bin/ukectl", {"desktop", "brightness-curve", "status"},
                     [this](bool ok, const QByteArray &data) {
            const auto state = ok ? QJsonDocument::fromJson(data).object() : QJsonObject{};
            const bool pending = state["pending"].toBool();
            const bool valid = state["schema"] == "org.uke.control.brightness-curve.v1"
                && state["pending"].isBool() && state.contains("pending_mode");
            panel["profileAvailable"] = valid && (!pending || brightnessProfiles.contains(state["pending_mode"].toString()));
            panel["profilePending"] = valid && pending;
            // A legacy queued choice is not live. Allow tapping it to apply now.
            auto mode = state["configured_mode"].toString();
            if (mode.isEmpty()) mode = QSettings("Uke", "PlasmaControls").value("brightnessProfile").toString();
            panel["brightnessProfile"] = valid && !pending && brightnessProfiles.contains(mode) ? mode : QString{};
        });
    }

    void readVrr(const QString &expected = {}) {
        displayQuery("/usr/bin/kscreen-doctor", {"--json"}, [this, expected](bool ok, const QByteArray &data) {
            const auto policy = ok ? uq::panelVrr(data, panel.value("output").toString()) : QString{};
            panel["external"] = ok && uq::hasExternalOutput(data);
            panel["vrrPolicy"] = policy;
            if (!expected.isEmpty()) {
                failed = failed || policy != expected;
                changingVrr = false;
            } else if (panel.value("automatic_brightness").toBool()) {
                readBrightnessProfile();
            }
        });
    }

    void readBalance() {
        const int balance = uke_qt_display_white_balance();
        if (balance < 0) {
            for (const auto key : {"trueTone", "strength", "warmth", "warmthLimit"}) panel.remove(key);
            return;
        }
        const int red = balance & 255, blue = (balance >> 8) & 255;
        panel["trueTone"] = bool(balance & (1 << 24));
        panel["strength"] = (balance >> 16) & 255;
        panel["warmth"] = blue - red;
        panel["warmthLimit"] = 100 - qMin(red, blue);
    }

    void readPanel() {
        if (displayBusy()) return;
        displayQuery("/usr/bin/uke-control", {"--json", "desktop", "plasma"}, [this](bool success, const QByteArray &data) {
            const auto object = success && data.size() <= 65536 ? QJsonDocument::fromJson(data).object() : QJsonObject{};
            panel.clear();
            if (object["schema"] != "org.uke.control.plasma.v1") {
                failed = true;
                return;
            }
            const auto connector = object["output"].toString().toUtf8();
            if (connector.isEmpty()) return;
            panel = object.toVariantMap();
            if (uke_qt_display_profiles(reinterpret_cast<const uint8_t *>(connector.constData()), connector.size())) {
                readBalance();
            }
            readVrr();
        });
    }

    void acceptTorch(const QByteArray &report) {
        const auto state = uke_qt_flashlight_state(report.constData(), false);
        torch = {{"available", state.available}, {"on", state.on}, {"level", state.level}, {"step", state.step}};
        // The broker has no change signal. Only recheck an illuminated torch.
        if (state.on) torchCheck.start();
        else torchCheck.stop();
        emit torchChanged();
        emit changed();
    }
    void readTorch() {
        if (torchBusy()) return;
        readingTorch = true;
        const auto generation = ++torchGeneration;
        auto call = QDBusMessage::createMethodCall("org.senemos.Uke.Torch", "/org/senemos/Uke/Torch",
                                                   "org.senemos.Uke.Torch1", "Status");
        auto *watcher = new QDBusPendingCallWatcher(QDBusConnection::systemBus().asyncCall(call, 3000), this);
        connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, watcher, generation] {
            QDBusPendingReply<QString> reply = *watcher;
            watcher->deleteLater();
            if (generation != torchGeneration) return;
            readingTorch = false;
            if (!reply.isValid()) failed = true;
            acceptTorch(reply.isValid() ? reply.value().toUtf8() : QByteArray{});
        });
    }
signals:
    void changed();
    void optionsChanged();
    void castChanged();
    void accessoriesChanged();
    void torchChanged();
    void chargeChanged();
    void chargeModeChanged();
private slots:
    void modeChanged(const QString &interface, const QVariantMap &values, const QStringList &invalid) {
        if (interface != "org.freedesktop.UPower.Device") return;
        if (invalid.contains("UkeChargeMode")) {
            setMode({});
            readMode();
        } else if (values.contains("UkeChargeMode")) {
            setMode(values.value("UkeChargeMode").toString());
        }
    }
    void batteryAdded(const QDBusObjectPath &path) {
        if (path.path() == batteryPath) readMode();
    }
    void batteryRemoved(const QDBusObjectPath &path) {
        if (path.path() == batteryPath) setMode({});
    }
    void bluezChanged(const QString &interface, const QVariantMap &values, const QStringList &invalid) {
        if (interface == "org.bluez.Battery1" || (interface == "org.bluez.Device1" &&
            (values.contains("Connected") || values.contains("Name") || invalid.contains("Connected"))))
            penUpdate.start();
    }
    void bluezDevicesChanged() { penUpdate.start(); }
    void powerChanged(const QString &, const QVariantMap &values, const QStringList &invalid) {
        if (values.contains("Online") || invalid.contains("Online")) cableUpdate.start();
    }
private:
    void apply(UkeQtSettingJob *job, Update update = Update::Panel, const QString &profile = {}) {
        setting.reset(job);
        usbBlocked = false;
        failed = !setting;
        if (setting) {
            auto *notify = new QSocketNotifier(uke_qt_setting_action_fd(setting.get()), QSocketNotifier::Read, this);
            connect(notify, &QSocketNotifier::activated, this, [this, notify, update, profile] {
                const auto result = uke_qt_setting_action_take(setting.get());
                if (result == UkeQtSettingPending) return;
                notify->setEnabled(false);
                notify->deleteLater();
                setting.reset();
                failed = result != UkeQtSettingConfirmed && result != UkeQtSettingCancelled;
                if (update == Update::Charge) readCharge();
                else if (update == Update::Profile) {
                    if (result == UkeQtSettingConfirmed) {
                        panel["brightnessProfile"] = profile;
                        panel["profilePending"] = false;
                        QSettings("Uke", "PlasmaControls").setValue("brightnessProfile", profile);
                    } else {
                        readBrightnessProfile();
                    }
                } else if (update == Update::Balance) {
                    readBalance();
                    if (!panel.contains("trueTone")) failed = true;
                } else if (update == Update::Session) readSession();
                else if (update == Update::Options) readOptions();
                else readPanel();
                emit changed();
            });
        }
        emit changed();
    }
public:
    QObject *usbSession() { return &usbSession_; }
    QVariantMap get_options() const { return options; }
    QVariantMap get_session() const { return sessionState; }
    bool sessionBusy() const { return bool(session); }
    bool get_locked() const { return usbBits.startsWith('1'); }
    QVariantMap get_cast() const {
        return {{"receivers", cast.receivers()}, {"status", cast.status()},
                {"sharing", cast.sharing()}, {"scanning", cast.scanning()}};
    }
    Q_INVOKABLE void searchDisplays() {
        if (cast.sharing()) cast.disconnectReceiver();
        else if (cast.scanning()) cast.stop();
        else cast.start();
    }
    Q_INVOKABLE void connectDisplay(const QString &path, const QString &mode, const QUrl &file) {
        usbBlocked = false;
        failed = (mode == "file" && (!file.isLocalFile() || !file.host().isEmpty()))
            || !cast.connectReceiver(path, mode, mode == "file" ? file.toLocalFile() : QString{});
        emit changed();
    }
    Q_INVOKABLE void requestKeyboard() {
        if (displayBusy() || !panel.value("external").toBool()) return;
        requestingKeyboard = true;
        failed = usbBlocked = false;
        displayQuery("/usr/bin/kscreen-doctor", {"--json"}, [this](bool ok, const QByteArray &data) {
            if (!ok || !uq::hasExternalOutput(data)) {
                panel["external"] = false;
                requestingKeyboard = false;
                failed = true;
                return;
            }
            auto call = QDBusMessage::createMethodCall("org.uke.PlasmaKeyboardRust", "/org/uke/PlasmaKeyboardRust",
                                                      "org.uke.PlasmaKeyboardRust", "RequestStatic");
            auto *watch = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(call, 4000), this);
            connect(watch, &QDBusPendingCallWatcher::finished, this, [this, watch] {
                QDBusPendingReply<bool> reply = *watch;
                watch->deleteLater();
                requestingKeyboard = false;
                failed = !reply.isValid() || !reply.value();
                emit changed();
            });
        });
    }
    Q_INVOKABLE void setNightTarget(int minutes) {
        if (applying() || session || !sessionState.value("night").toBool() || minutes < 0 || minutes > 1441) return;
        apply(uke_qt_quick_setting_start(UkeQuickSetting::NightTarget, minutes).job, Update::Session);
    }
    Q_INVOKABLE void setLocked(bool enabled) {
        if (applying() || usbJob || get_usb() != 1 || get_locked() == enabled) return;
        failed = usbBlocked = false;
        writingUsb = true;
        runUsb((enabled ? QString("1") : QString("0")) + usbBits.right(1));
    }
    Q_INVOKABLE void setSerial(bool enabled) {
        if (applying() || session || !sessionState.contains("serial")) return;
        if (enabled ? (get_usb() != 1 || !sessionState.value("ready").toBool())
                    : !sessionState.value("owned").toBool()) return;
        apply(uke_qt_tray_serial(enabled), Update::Session);
    }
    Q_INVOKABLE void setNight(bool enabled) {
        if (applying() || session || !sessionState.contains("night") ||
            sessionState.value("night").toBool() == enabled) return;
        apply(uke_qt_quick_setting_start(UkeQuickSetting::Night, enabled).job, Update::Session);
    }
    Q_INVOKABLE void setWet(bool enabled) {
        if (applying() || !options.contains("wet") || uke_qt_wet_touch_filter_value() < 0) return;
        apply(uke_qt_quick_setting_start(UkeQuickSetting::Wet, enabled).job, Update::Options);
    }
    Q_INVOKABLE void setSleep(bool enabled) {
        if (applying() || !options.contains("sleep")) return;
        apply(uke_qt_tray_sleep(enabled).job, Update::Options);
    }
    Q_INVOKABLE void setVrrPolicy(const QString &policy) {
        const auto previous = panel.value("vrrPolicy").toString();
        if (displayBusy() || !uq::vrrPolicies.contains(policy) || previous == policy ||
            !uq::vrrPolicies.contains(previous)) return;
        const auto output = panel.value("output").toString();
        changingVrr = true;
        failed = usbBlocked = false;
        // Recheck the same panel before applying. A different session setting
        // or a disconnected panel invalidates the selection in the popup.
        displayQuery("/usr/bin/kscreen-doctor", {"--json"}, [this, output, previous, policy](bool ok, const QByteArray &data) {
            const auto current = ok ? uq::panelVrr(data, output) : QString{};
            if (current != previous) {
                panel["vrrPolicy"] = current;
                failed = current != policy;
                changingVrr = false;
                return;
            }
            displayQuery("/usr/bin/kscreen-doctor", {"output." + output + ".vrrpolicy." + policy},
                         [this, policy](bool applied, const QByteArray &) {
                failed = !applied;
                readVrr(policy);
            });
        });
    }
    Q_INVOKABLE void setFloor(int hz) {
        if (applying() || !options.contains("floor") || hz < 30 || hz > options.value("maximum").toInt()) return;
        apply(uke_qt_quick_setting_start(UkeQuickSetting::Vrr, hz).job, Update::Options);
    }
    QVariantMap get_panel() const { return panel; }
    QVariantMap get_torch() const { return torch; }
    QVariantMap get_charge() const { return charge; }
    int get_pen() const { return pen; }
    bool get_keyboard() const { return keyboard; }
    int get_usb() const { return usbBits.isEmpty() ? -1 : int(usbBits.endsWith('0')); }
    bool get_failed() const { return failed; }
    bool get_usbBlocked() const { return usbBlocked; }
    bool applying() const { return requestingKeyboard || changingVrr || setting || writingUsb || light || (limits && !charge.isEmpty()); }
    bool displayBusy() const { return query || applying(); }
    bool torchBusy() const { return readingTorch || light; }
    QString chargeMode() const { return mode; }
    QuickControls() {
        connect(&cast, &uq::MiracastDiscovery::changed, this, &QuickControls::castChanged);
        screens.setInterval(180);
        screens.setSingleShot(true);
        connect(qGuiApp, &QGuiApplication::screenAdded, this, [this] { screens.start(); });
        connect(qGuiApp, &QGuiApplication::screenRemoved, this, [this] {
            panel["external"] = false;
            emit changed();
            screens.start();
        });
        connect(&screens, &QTimer::timeout, this, [this] {
            if (displayBusy()) screens.start();
            else readPanel();
        });
        readOptions();
        readSession();
        qDBusRegisterMetaType<Interfaces>();
        qDBusRegisterMetaType<Devices>();
        auto bus = QDBusConnection::systemBus();
        const auto service = QStringLiteral("org.freedesktop.UPower");
        bus.connect(service, batteryPath, "org.freedesktop.DBus.Properties", "PropertiesChanged",
                    this, SLOT(modeChanged(QString,QVariantMap,QStringList)));
        bus.connect(service, "/org/freedesktop/UPower", service, "DeviceAdded",
                    this, SLOT(batteryAdded(QDBusObjectPath)));
        bus.connect(service, "/org/freedesktop/UPower", service, "DeviceRemoved",
                    this, SLOT(batteryRemoved(QDBusObjectPath)));
        auto *power = new QDBusServiceWatcher(service, bus, QDBusServiceWatcher::WatchForOwnerChange, this);
        connect(power, &QDBusServiceWatcher::serviceOwnerChanged, this,
                [this](const QString &, const QString &, const QString &owner) {
            setMode({});
            if (!owner.isEmpty()) readMode();
        });
        readMode();
        cableUpdate.setInterval(450);
        cableUpdate.setSingleShot(true);
        connect(&cableUpdate, &QTimer::timeout, this, &QuickControls::readSession);
        bus.connect("org.freedesktop.UPower", "", "org.freedesktop.DBus.Properties", "PropertiesChanged",
                    this, SLOT(powerChanged(QString,QVariantMap,QStringList)));
        penUpdate.setSingleShot(true);
        penUpdate.setInterval(250);
        connect(&penUpdate, &QTimer::timeout, this, &QuickControls::readPen);
        bus.connect("org.bluez", "", "org.freedesktop.DBus.Properties", "PropertiesChanged",
                    this, SLOT(bluezChanged(QString,QVariantMap,QStringList)));
        for (const auto *event : {"InterfacesAdded", "InterfacesRemoved"})
            bus.connect("org.bluez", "/", "org.freedesktop.DBus.ObjectManager", event,
                        this, SLOT(bluezDevicesChanged()));
        auto *bluez = new QDBusServiceWatcher("org.bluez", bus, QDBusServiceWatcher::WatchForOwnerChange, this);
        connect(bluez, &QDBusServiceWatcher::serviceOwnerChanged, this, &QuickControls::bluezDevicesChanged);
        inputs.addPath("/dev/input");
        connect(&inputs, &QFileSystemWatcher::directoryChanged, this, &QuickControls::readKeyboard);
        torchCheck.setSingleShot(true);
        torchCheck.setInterval(3000);
        connect(&torchCheck, &QTimer::timeout, this, &QuickControls::readTorch);
        readPanel();
        readCharge();
        runUsb();
        readKeyboard();
        readPen();
        readTorch();
    }
    ~QuickControls() override {
        for (auto *process : {query, usbJob, alarmJob}) {
            if (!process) continue;
            process->disconnect(this);
            process->kill();
        }
    }
    Q_INVOKABLE void setUsb(bool enabled) {
        if (applying() || usbJob || usbBits.size() != 2 || get_usb() == enabled) return;
        failed = usbBlocked = false;
        writingUsb = true;
        // Keep the lock-screen policy. The helper rejects a stale pair.
        runUsb(usbBits.left(1) + (enabled ? "0" : "1"));
    }
    Q_INVOKABLE void setCharge(int start, int stop) {
        if (applying() || limits || !charge.value("admitted").toBool() || !validPair(start, stop)) return;
        apply(uke_qt_tray_charge(start, stop), Update::Charge);
    }
    Q_INVOKABLE void setTrueTone(bool automatic) {
        if (displayBusy() || !panel.contains("trueTone")) return;
        apply(uke_qt_quick_setting_start(UkeQuickSetting::Automatic, automatic).job, Update::Balance);
    }
    Q_INVOKABLE void setStrength(int level) {
        if (displayBusy() || !panel.value("trueTone").toBool() || level < 0 || level > 6) return;
        apply(uke_qt_quick_setting_start(UkeQuickSetting::Strength, level).job, Update::Balance);
    }
    Q_INVOKABLE void setBrightnessProfile(const QString &mode) {
        if (displayBusy() || !panel.value("automatic_brightness").toBool() ||
            !panel.value("profileAvailable").toBool() || !brightnessProfiles.contains(mode)) return;
        const auto index = static_cast<std::uint32_t>(brightnessProfiles.indexOf(mode));
        apply(uke_qt_brightness_profile_start(index).job, Update::Profile, mode);
    }
    Q_INVOKABLE void setWarmth(int value) {
        const int limit = panel.value("warmthLimit").toInt();
        if (displayBusy() || !panel.contains("warmth") || value < -limit || value > limit) return;
        apply(uke_qt_quick_setting_start(UkeQuickSetting::Warmth, value + 100).job, Update::Balance);
    }
    Q_INVOKABLE void preference(const QString &id, const QString &choice) {
        const auto name = id.toUtf8(), value = choice.toUtf8();
        if ((name != "desktop.brightness" && name != "desktop.rotation") ||
            (value != "on" && value != "off" && !(name == "desktop.rotation" && value == "tablet"))) return;
        if (displayBusy() || panel.isEmpty()) return;
        if (name == "desktop.brightness" && panel.value("automatic_brightness").typeId() != QMetaType::Bool) return;
        if (name == "desktop.rotation" && (panel.value("rotation").typeId() != QMetaType::Bool ||
            (value == "tablet" && !panel.value("tablet_rotation_supported").toBool()))) return;
        const auto launch = uke_qt_desktop_preference_start(
            reinterpret_cast<const uint8_t *>(name.constData()), name.size(),
            reinterpret_cast<const uint8_t *>(value.constData()), value.size());
        apply(launch.job);
    }
    Q_INVOKABLE void flashlight(int level) {
        if (applying() || !torch.value("available").toBool()) return;
        if (level != 0 && ((level != 50 && level != 100) || torch.value("step") != 50)) return;
        torchCheck.stop();
        ++torchGeneration;
        readingTorch = false;
        usbBlocked = false;
        light.reset(uke_qt_flashlight_start(level > 0, level));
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
};

// A stationary Kirigami.Icon can keep its rendered texture across theme
// changes. Schedule a fresh lookup on the shell's existing compact item.
class TrayIconRefresh : public QObject {
    Q_OBJECT
    Q_PROPERTY(QQuickItem *target READ target WRITE setTarget)
public:
    TrayIconRefresh() {
        connect(KIconLoader::global(), &KIconLoader::iconChanged, this, [this] {
            if (item) item->polish();
        });
    }
    QQuickItem *target() const { return item.data(); }
    void setTarget(QQuickItem *target) { item = target; }
private:
    QPointer<QQuickItem> item;
};

class QuickControlsPlugin : public QQmlExtensionPlugin {
    Q_OBJECT
    Q_PLUGIN_METADATA(IID QQmlExtensionInterface_iid)
public:
    void registerTypes(const char *uri) override {
        qmlRegisterType<QuickControls>(uri, 1, 0, "QuickControls");
        qmlRegisterType<TrayIconRefresh>(uri, 1, 0, "TrayIconRefresh");
    }
};
#include "quick-controls.moc"
