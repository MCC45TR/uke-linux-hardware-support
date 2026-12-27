// SPDX-License-Identifier: MIT
#include "saver-refresh.hpp"
#include <QFileSystemWatcher>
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
static bool localDisplay(bool &locked, bool blanked, bool singlePanel = true) {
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
           get("Type").toString() == "wayland" && (!singlePanel || panelOnly(blanked));
}

static const QString ppd = "org.freedesktop.UPower.PowerProfiles";
static const QString ppdPath = "/org/freedesktop/UPower/PowerProfiles";

class SaverScreen final : public QObject {
    Q_OBJECT
    QDBusServiceWatcher owners;
    QFileSystemWatcher playback;
    const QString journal;
    const QString playbackLock = QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation)
                                 + "/uke-content-refresh.lock";
    static QByteArray doctor(const QString &arg) {
        QProcess p;
        p.start("/usr/bin/kscreen-doctor", {arg});
        if (!p.waitForFinished(2500) || p.exitStatus() != QProcess::NormalExit || p.exitCode()) return {};
        return arg == "-j" ? p.readAllStandardOutput() : QByteArray("ok");
    }
    static uq::SaverRefresh readPanel() {
        return uq::SaverRefresh::read(QJsonDocument::fromJson(doctor("-j")).object());
    }
    bool apply(bool saver) {
        if (!saver && !QFile::exists(journal)) return true;
        QFile board("/proc/device-tree/compatible");
        if (!board.open(QIODevice::ReadOnly) || !board.read(1024).split(char(0)).contains("xiaomi,uke")) return false;
        bool locked;
        if (!localDisplay(locked, false, false)) return false;
        QLockFile lock(playbackLock);
        if (!lock.tryLock()) {
            playback.addPath(playbackLock);
            return false;
        }
        QFile f(journal);
        QJsonObject record;
        if (f.exists()) {
            if (f.size() > 8192 || !f.open(QIODevice::ReadOnly)) return false;
            record = QJsonDocument::fromJson(f.readAll()).object();
            if (record.isEmpty()) return false;
        }
        const auto screen = readPanel();
        if (screen.current.isEmpty()) return false;
        if (!record.isEmpty() && record["output"].toString() != screen.connector) return false;
        const auto target = screen.target(saver, record);
        if (target.isEmpty()) {
            // A manual change takes precedence. Never guess a missing original mode.
            if (saver || record.isEmpty()) return true;
            if (screen.matches(screen.current, record["applied"].toObject())) return false;
            return QFile::remove(journal);
        }
        if (saver) {
            QSaveFile out(journal);
            const auto data = QJsonDocument(QJsonObject{{"output", screen.connector},
                {"original", screen.current}, {"applied", target}}).toJson(QJsonDocument::Compact);
            if (!out.open(QIODevice::WriteOnly) || out.write(data) != data.size() || !out.commit()) return false;
        }
        if (doctor("output." + screen.connector + ".mode." + target["id"].toString()).isEmpty()) return false;
        const auto after = readPanel();
        if (after.connector != screen.connector || !screen.matches(after.current, target)) return false;
        return saver || QFile::remove(journal);
    }
private slots:
    void update() {
        const auto profile = propertyOf(ppd, ppdPath, ppd, "ActiveProfile").toString();
        if (!apply(profile == "power-saver")) qWarning("Could not apply power profile refresh preference");
    }
    void changed(const QString &iface, const QVariantMap &values, const QStringList &invalid) {
        if ((iface == ppd && (values.contains("ActiveProfile") || invalid.contains("ActiveProfile"))) ||
            values.contains("ActiveSession") || values.contains("LidClosed")) update();
    }
    void resume(bool asleep) { if (!asleep) update(); }
public:
    explicit SaverScreen(const QString &dir) : journal(dir + "/saver-refresh.json") {}
    bool restore() { return apply(false); }
    bool start() {
        auto bus = QDBusConnection::systemBus();
        owners.setConnection(bus);
        owners.addWatchedService(ppd);
        connect(&owners, &QDBusServiceWatcher::serviceOwnerChanged, this, &SaverScreen::update);
        connect(&playback, &QFileSystemWatcher::fileChanged, this, &SaverScreen::update);
        if (!bus.connect(ppd, ppdPath, props, "PropertiesChanged", this, SLOT(changed(QString,QVariantMap,QStringList))) ||
            !bus.connect(login, manager + "/seat/seat0", props, "PropertiesChanged", this, SLOT(changed(QString,QVariantMap,QStringList))) ||
            !bus.connect(login, manager, props, "PropertiesChanged", this, SLOT(changed(QString,QVariantMap,QStringList))) ||
            !bus.connect(login, manager, login + ".Manager", "PrepareForSleep", this, SLOT(resume(bool))) ||
            !QDBusConnection::sessionBus().connect("org.freedesktop.ScreenSaver", {}, "org.freedesktop.ScreenSaver",
                                                  "ActiveChanged", this, SLOT(resume(bool)))) return false;
        QTimer::singleShot(0, this, &SaverScreen::update);
        return true;
    }
};

class MotionScreen final : public QObject {
    Q_OBJECT
    QDBusConnection system = QDBusConnection::systemBus(), session = QDBusConnection::sessionBus();
    QElapsedTimer clock;
    QTimer settle, expiry, reclaim;
    QDBusServiceWatcher owners;
    State motion;
    bool lift, hold;
    uint cookie = 0;
    QString powerOwner, sensorOwner;

    QString tilt() const {
        if (sensorOwner.isEmpty()) return {};
        return propertyOf(sensorOwner, sensorPath, sensor, "AccelerometerTilt").toString();
    }
    bool claim() {
        auto *bus = system.interface();
        if (!bus) return false;
        auto owner = bus->serviceOwner(sensor).value();
        if (owner.isEmpty()) {
            if (!bus->startService(sensor).isValid()) return false;
            owner = bus->serviceOwner(sensor).value();
        }
        if (owner.isEmpty() || request(system, owner, sensorPath, sensor, "ClaimAccelerometer").type() != QDBusMessage::ReplyMessage)
            return false;
        sensorOwner = owner;
        reclaim.stop();
        sample(tilt());
        return true;
    }
    void sensorChanged(const QString &, const QString &previous, const QString &current) {
        // Auto-activation may queue a name change for the owner that already
        // answered our claim. Never claim it twice or reuse the old posture.
        if (current == sensorOwner || (!sensorOwner.isEmpty() && previous != sensorOwner)) return;
        sensorOwner.clear();
        reset();
        if (current.isEmpty()) reclaim.start();
        else if (!claim()) QCoreApplication::exit(1);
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
    void properties(const QString &iface, const QVariantMap &changed, const QStringList &invalid,
                    const QDBusMessage &message) {
        if (iface == sensor) {
            if (sensorOwner.isEmpty() || message.service() != sensorOwner) return;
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
    }
    bool start() {
        // Allow normal D-Bus activation after the same delay as RestartSec
        // if the proxy did not come back on its own.
        reclaim.setSingleShot(true);
        reclaim.setInterval(30000);
        connect(&reclaim, &QTimer::timeout, this, [this] {
            if (sensorOwner.isEmpty() && !claim()) QCoreApplication::exit(1);
        });
        owners.setConnection(system);
        connect(&owners, &QDBusServiceWatcher::serviceOwnerChanged, this, &MotionScreen::sensorChanged);
        owners.addWatchedService(sensor);
        const auto changed = SLOT(properties(QString,QVariantMap,QStringList,QDBusMessage));
        if (!system.connect(sensor, sensorPath, props, "PropertiesChanged", this, changed) ||
            !system.connect(login, manager, props, "PropertiesChanged", this, changed) ||
            !system.connect(login, manager + "/seat/seat0", props, "PropertiesChanged", this, changed) ||
            !system.connect(login, manager, login + ".Manager", "PrepareForSleep", this, SLOT(sleeping(bool))) ||
            !session.connect("org.freedesktop.ScreenSaver", {}, "org.freedesktop.ScreenSaver", "ActiveChanged", this, SLOT(lockChanged(bool))))
            return false;
        clock.start();
        return claim();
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
    if (flags < 0 || flags > 7) return 1;
    if (args == QStringList{"--service"}) {
        if (!flags) return 0;
        MotionScreen screen(flags & 1, flags & 2);
        SaverScreen saver(dir);
        if ((flags & 3) && !screen.start()) return 1;
        if ((flags & 4) && !saver.start()) return 1;
        if (!QDBusConnection::sessionBus().registerService(service)) return 1;
        return app.exec();
    }
    if (args.value(0) != "--settings" || (args.size() != 1 && args.size() != 3)) return 2;
    QLockFile lock(file + ".lock");
    if (args.size() == 3) {
        const int bit = args[1] == "lift" ? 1 : args[1] == "hold" ? 2 : args[1] == "saver60" ? 4 : 0;
        if (!bit || (args[2] != "on" && args[2] != "off")) return 2;
        if (!QDir().mkpath(dir) || !lock.tryLock()) return 1;
        const int old = bytes(file).toInt();
        if (old < 0 || old > 7) return 1;
        flags = args[2] == "on" ? old | bit : old & ~bit;
        if (!store(file, flags)) return 1;
        if (!configure(flags != 0) || ((old & 4) && !(flags & 4) && !SaverScreen(dir).restore())) {
            if (store(file, old)) configure(old != 0);
            return 1;
        }
    }
    const bool running = QDBusConnection::sessionBus().interface() &&
        QDBusConnection::sessionBus().interface()->isServiceRegistered(service).value();
    const auto result = QJsonDocument(QJsonObject{{"lift", bool(flags & 1)}, {"hold", bool(flags & 2)},
                                                 {"saver60", bool(flags & 4)}, {"running", running}}).toJson(QJsonDocument::Compact);
    puts(result.constData());
    return 0;
}
#include "motion-screen.moc"
