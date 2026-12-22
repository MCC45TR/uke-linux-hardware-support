// SPDX-License-Identifier: MIT
#include "motion-state.hpp"
#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QSaveFile>
#include <QLockFile>
#include <QJsonDocument>
#include <QJsonObject>
#include <QProcess>
#include <QStandardPaths>
#include <QTimer>
#include <QElapsedTimer>
#include <QtDBus>
#include <unistd.h>

using State = uq::MotionState;
static const QString sensor = "net.hadess.SensorProxy", sensorPath = "/net/hadess/SensorProxy";
static const QString agent = "org.kde.Solid.PowerManagement";
static const QString policy = agent + ".PolicyAgent", policyPath = "/org/kde/Solid/PowerManagement/PolicyAgent";
static const QString login = "org.freedesktop.login1", manager = "/org/freedesktop/login1";
static const QString props = "org.freedesktop.DBus.Properties", service = "org.uke.MotionScreen";
static const QString unit = "uke-motion-screen.service";

static QByteArray bytes(const QString &path) {
    QFile f(path);
    return f.open(QIODevice::ReadOnly) ? f.read(256).trimmed() : QByteArray{};
}
static QDBusMessage request(QDBusConnection bus, const QString &dest, const QString &path,
                            const QString &iface, const QString &method, QVariantList args = {}) {
    auto m = QDBusMessage::createMethodCall(dest, path, iface, method);
    m.setArguments(args);
    return bus.call(m, QDBus::Block, 2500);
}
static QVariant propertyOf(const QString &dest, const QString &path, const QString &iface, const QString &name) {
    QDBusReply<QDBusVariant> r = request(QDBusConnection::systemBus(), dest, path, props, "Get", {iface, name});
    return r.isValid() ? r.value().variant() : QVariant{};
}
static bool panelOnly(bool blanked) {
    bool builtIn = false;
    QDir drm("/sys/class/drm");
    for (const auto &name : drm.entryList({"card*-*"}, QDir::Dirs)) {
        const auto stem = drm.filePath(name) + "/";
        if (name.contains("-Writeback-")) continue;
        const auto status = bytes(stem + "status");
        if (name.contains("-DSI-")) {
            if (builtIn || !State::internalPanel(status, bytes(stem + "enabled"), blanked)) return false;
            builtIn = true;
        } else if (status != "disconnected") return false;
    }
    return builtIn;
}
static bool localDisplay(bool &locked, bool blanked) {
    const auto lid = propertyOf(login, manager, login + ".Manager", "LidClosed");
    if (!lid.isValid() || lid.toBool()) return false;
    auto seat = propertyOf(login, manager + "/seat/seat0", login + ".Seat", "ActiveSession");
    if (!seat.canConvert<QDBusArgument>()) return false;
    const auto pair = seat.value<QDBusArgument>();
    QString id;
    QDBusObjectPath path;
    pair.beginStructure();
    pair >> id >> path;
    pair.endStructure();
    if (id.isEmpty() || path.path().isEmpty()) return false;
    auto get = [&](const QString &key) {return propertyOf(login, path.path(), login + ".Session", key);};
    auto who = get("User");
    if (!who.canConvert<QDBusArgument>()) return false;
    const auto user = who.value<QDBusArgument>();
    uint uid = 0;
    QDBusObjectPath unused;
    user.beginStructure();
    user >> uid >> unused;
    user.endStructure();
    auto hint = get("LockedHint");
    locked = !hint.isValid() || hint.toBool();
    return uid == getuid() && get("Active").toBool() && get("Class").toString() == "user" &&
           get("Type").toString() == "wayland" && panelOnly(blanked);
}

class MotionScreen final : public QObject {
    Q_OBJECT
    QDBusConnection system = QDBusConnection::systemBus(), session = QDBusConnection::sessionBus();
    QElapsedTimer clock;
    QTimer settle, expiry;
    QDBusServiceWatcher owners;
    State motion;
    bool lift, hold;
    uint cookie = 0;
    QString powerOwner;

    QString tilt() const {
        return propertyOf(sensor, sensorPath, sensor, "AccelerometerTilt").toString();
    }
    void release() {
        settle.stop();
        expiry.stop();
        if (!powerOwner.isEmpty()) {
            const auto result = request(session, powerOwner, policyPath, policy, "ReleaseInhibition", {cookie});
            powerOwner.clear();
            if (result.type() != QDBusMessage::ReplyMessage)
                QCoreApplication::exit(1); // disconnect releases any remaining lease
        }
    }
    void sample(const QString &value) {
        const auto action = motion.update(value, clock.elapsed());
        if (action == State::Release) release();
        if (action == State::Confirm) settle.start(State::settleMs);
    }
    void confirm() {
        bool locked = true;
        if (!State::reading(tilt())) return;
        const auto power = bytes("/sys/class/backlight/uke-backlight/bl_power");
        const auto brightness = bytes("/sys/class/backlight/uke-backlight/actual_brightness");
        if ((power != "0" && power != "4") || brightness.isEmpty() || !localDisplay(locked, power == "4")) return;
        const bool dark = power != "0" || brightness == "0";
        if (dark) {
            if (!lift) return;
            QProcess wake;
            wake.start("/usr/bin/kscreen-doctor", {"--dpms", "on"});
            if (!wake.waitForFinished(3000) || wake.exitStatus() != QProcess::NormalExit || wake.exitCode()) return;
        }
        if (!hold || locked || !powerOwner.isEmpty()) return;
        QDBusReply<bool> saver = request(session, "org.freedesktop.ScreenSaver", "/ScreenSaver",
                                        "org.freedesktop.ScreenSaver", "GetActive");
        if (!saver.isValid() || saver.value()) return;
        const QString dest = session.interface()->serviceOwner(agent).value();
        if (dest.isEmpty()) return;
        // PowerDevil ChangeScreenSettings. No simulated user input or unlock.
        QDBusReply<uint> reply = request(session, dest, policyPath, policy, "AddInhibition",
                                         {4u, "Uke Control", "Reading on the tablet"});
        if (!reply.isValid()) {
            QCoreApplication::exit(1);
            return;
        }
        cookie = reply.value();
        powerOwner = dest;
        expiry.start(State::holdMs);
    }
private slots:
    void properties(const QString &iface, const QVariantMap &changed, const QStringList &invalid) {
        if (iface == sensor) {
            if (invalid.contains("AccelerometerTilt") || changed.contains("HasAccelerometer")) {
                reset();
            } else if (changed.contains("AccelerometerTilt")) {
                sample(changed.value("AccelerometerTilt").toString());
            }
        } else if (changed.contains("LidClosed") || changed.contains("ActiveSession") ||
                   invalid.contains("LidClosed") || invalid.contains("ActiveSession")) reset();
    }
    void reset() { release(); motion = State{}; }
    void lockChanged(bool locked) { if (locked) release(); }
    void sleeping(bool entering) { reset(); if (!entering) sample(tilt()); }
public:
    MotionScreen(bool wake, bool keep) : lift(wake), hold(keep) {
        settle.setSingleShot(true);
        expiry.setSingleShot(true);
        connect(&settle, &QTimer::timeout, this, &MotionScreen::confirm);
        connect(&expiry, &QTimer::timeout, this, &MotionScreen::release);
        owners.setConnection(system);
        owners.addWatchedService(sensor);
        connect(&owners, &QDBusServiceWatcher::serviceOwnerChanged, this, [this] {
            reset();
            QCoreApplication::exit(1);
        });
    }
    bool start() {
        if (request(system, sensor, sensorPath, sensor, "ClaimAccelerometer").type() != QDBusMessage::ReplyMessage)
            return false;
        if (!system.connect(sensor, sensorPath, props, "PropertiesChanged", this, SLOT(properties(QString,QVariantMap,QStringList))) ||
            !system.connect(login, manager, props, "PropertiesChanged", this, SLOT(properties(QString,QVariantMap,QStringList))) ||
            !system.connect(login, manager + "/seat/seat0", props, "PropertiesChanged", this, SLOT(properties(QString,QVariantMap,QStringList))) ||
            !system.connect(login, manager, login + ".Manager", "PrepareForSleep", this, SLOT(sleeping(bool))) ||
            !session.connect("org.freedesktop.ScreenSaver", {}, "org.freedesktop.ScreenSaver", "ActiveChanged", this, SLOT(lockChanged(bool))))
            return false;
        clock.start();
        sample(tilt());
        return session.registerService(service);
    }
};

static bool store(const QString &file, int flags) {
    if (!flags) return !QFile::exists(file) || QFile::remove(file);
    QSaveFile out(file);
    return out.open(QIODevice::WriteOnly) && out.write(QByteArray::number(flags)) == 1 && out.commit();
}
static bool configure(bool enable) {
    QProcess p;
    p.start("/usr/bin/systemctl", {"--user", enable ? "restart" : "stop", unit});
    return p.waitForFinished(12500) && p.exitStatus() == QProcess::NormalExit && !p.exitCode();
}
int main(int argc, char **argv) {
    QCoreApplication app(argc, argv);
    if (!getuid()) return 1;
    const auto args = app.arguments().mid(1);
    const auto dir = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + "/uke-control";
    const auto file = dir + "/motion-screen";
    int flags = bytes(file).toInt();
    if (flags < 0 || flags > 3) return 1;
    if (args == QStringList{"--service"}) {
        if (!flags) return 0;
        MotionScreen screen(flags & 1, flags & 2);
        if (!screen.start()) return 1;
        return app.exec();
    }
    if (args.value(0) != "--settings" || (args.size() != 1 && args.size() != 3)) return 2;
    QLockFile lock(file + ".lock");
    if (args.size() == 3) {
        const int bit = args[1] == "lift" ? 1 : args[1] == "hold" ? 2 : 0;
        if (!bit || (args[2] != "on" && args[2] != "off")) return 2;
        if (!QDir().mkpath(dir) || !lock.tryLock()) return 1;
        const int old = bytes(file).toInt();
        if (old < 0 || old > 3) return 1;
        flags = args[2] == "on" ? old | bit : old & ~bit;
        if (!store(file, flags)) return 1;
        if (!configure(flags != 0)) {
            if (store(file, old)) configure(old != 0);
            return 1;
        }
    }
    const bool running = QDBusConnection::sessionBus().interface() &&
        QDBusConnection::sessionBus().interface()->isServiceRegistered(service).value();
    const auto result = QJsonDocument(QJsonObject{{"lift", bool(flags & 1)}, {"hold", bool(flags & 2)},
                                                 {"running", running}}).toJson(QJsonDocument::Compact);
    puts(result.constData());
    return 0;
}
#include "motion-screen.moc"
