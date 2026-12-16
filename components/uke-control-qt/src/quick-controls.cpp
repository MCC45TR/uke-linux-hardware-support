// SPDX-License-Identifier: MIT
#include "native.hpp"
#include <QDBusConnection>
#include <QDBusMetaType>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusServiceWatcher>
#include <QDir>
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
// until readback, even if the authentication dialog takes focus.
class QuickControls : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantMap panel READ get_panel NOTIFY changed)
    Q_PROPERTY(QVariantMap torch READ get_torch NOTIFY torchChanged)
    Q_PROPERTY(QVariantMap charge READ get_charge NOTIFY chargeChanged)
    Q_PROPERTY(int usb READ get_usb NOTIFY changed)
    Q_PROPERTY(int pen READ get_pen NOTIFY accessoriesChanged)
    Q_PROPERTY(bool keyboard READ get_keyboard NOTIFY accessoriesChanged)
    Q_PROPERTY(bool applying READ applying NOTIFY changed)
    Q_PROPERTY(bool displayBusy READ displayBusy NOTIFY changed)
    Q_PROPERTY(bool torchBusy READ torchBusy NOTIFY changed)
    Q_PROPERTY(bool failed READ get_failed NOTIFY changed)
    Q_PROPERTY(bool usbBlocked READ get_usbBlocked NOTIFY changed)

    QVariantMap panel, torch, charge;
    QString usbBits;
    bool failed = false, readingTorch = false, usbBlocked = false;
    bool keyboard = false, writingUsb = false;
    int pen = -2; // -2 disconnected, -1 connected without a battery report
    QFileSystemWatcher inputs;
    QTimer penUpdate, torchCheck;
    quint64 penGeneration = 0, torchGeneration = 0;
    std::unique_ptr<UkeQtKernelRead, decltype(&uke_qt_kernel_read_drop)> limits{nullptr, uke_qt_kernel_read_drop};
    std::unique_ptr<UkeQtSettingJob, decltype(&uke_qt_setting_action_drop)> setting{nullptr, uke_qt_setting_action_drop};
    std::unique_ptr<UkeQtFlashlightJob, decltype(&uke_qt_flashlight_drop)> light{nullptr, uke_qt_flashlight_drop};
    QProcess *query = nullptr, *usbJob = nullptr;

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
        else job->start("/usr/bin/pkexec", {tool, "set", usbBits, next});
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
                if (!panel.isEmpty()) {
                    const auto connector = panel.value("output").toString().toUtf8();
                    if (uke_qt_display_profiles(reinterpret_cast<const uint8_t *>(connector.constData()), connector.size())) {
                        const int balance = uke_qt_display_white_balance();
                        if (balance >= 0) panel["trueTone"] = bool(balance & (1 << 24));
                    }
                }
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
    void accessoriesChanged();
    void torchChanged();
    void chargeChanged();
private slots:
    void bluezChanged(const QString &interface, const QVariantMap &values, const QStringList &invalid) {
        if (interface == "org.bluez.Battery1" || (interface == "org.bluez.Device1" &&
            (values.contains("Connected") || values.contains("Name") || invalid.contains("Connected"))))
            penUpdate.start();
    }
    void bluezDevicesChanged() { penUpdate.start(); }
private:
    void apply(UkeQtSettingJob *job, bool charging = false) {
        setting.reset(job);
        usbBlocked = false;
        failed = !setting;
        if (setting) {
            auto *notify = new QSocketNotifier(uke_qt_setting_action_fd(setting.get()), QSocketNotifier::Read, this);
            connect(notify, &QSocketNotifier::activated, this, [this, notify, charging] {
                const auto result = uke_qt_setting_action_take(setting.get());
                if (result == UkeQtSettingPending) return;
                notify->setEnabled(false);
                notify->deleteLater();
                setting.reset();
                failed = result != UkeQtSettingConfirmed && result != UkeQtSettingCancelled;
                if (charging) readCharge();
                else readPanel();
                emit changed();
            });
        }
        emit changed();
    }
public:
    QVariantMap get_panel() const { return panel; }
    QVariantMap get_torch() const { return torch; }
    QVariantMap get_charge() const { return charge; }
    int get_pen() const { return pen; }
    bool get_keyboard() const { return keyboard; }
    int get_usb() const { return usbBits.isEmpty() ? -1 : int(usbBits.endsWith('0')); }
    bool get_failed() const { return failed; }
    bool get_usbBlocked() const { return usbBlocked; }
    bool applying() const { return setting || writingUsb || light || (limits && !charge.isEmpty()); }
    bool displayBusy() const { return query || applying(); }
    bool torchBusy() const { return readingTorch || light; }
    QuickControls() {
        qDBusRegisterMetaType<Interfaces>();
        qDBusRegisterMetaType<Devices>();
        auto bus = QDBusConnection::systemBus();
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
        for (auto *process : {query, usbJob}) {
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
        const auto first = QByteArray::number(start), last = QByteArray::number(stop);
        apply(uke_qt_charge_apply_start(reinterpret_cast<const uint8_t *>(first.constData()), first.size(),
                                        reinterpret_cast<const uint8_t *>(last.constData()), last.size()), true);
    }
    Q_INVOKABLE void setTrueTone(bool automatic) {
        if (displayBusy() || !panel.contains("trueTone")) return;
        const int current = uke_qt_display_white_balance();
        if (current < 0) { failed = true; readPanel(); return; }
        const auto value = QString("%1,%2,%3,%4").arg(current & 255).arg((current >> 8) & 255)
                           .arg(int(automatic)).arg((current >> 16) & 255).toLatin1();
        apply(uke_qt_display_white_balance_start(reinterpret_cast<const uint8_t *>(value.constData()), value.size()).job);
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

class QuickControlsPlugin : public QQmlExtensionPlugin {
    Q_OBJECT
    Q_PLUGIN_METADATA(IID QQmlExtensionInterface_iid)
public:
    void registerTypes(const char *uri) override {
        qmlRegisterType<QuickControls>(uri, 1, 0, "QuickControls");
    }
};
#include "quick-controls.moc"
