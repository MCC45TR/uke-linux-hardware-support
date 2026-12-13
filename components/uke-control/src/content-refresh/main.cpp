// SPDX-License-Identifier: MIT
#include "policy.hpp"

#include <KIdleTime>
#include <QFile>
#include <QFileInfo>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocalSocket>
#include <QLockFile>
#include <QMap>
#include <QProcess>
#include <QSaveFile>
#include <QSocketNotifier>
#include <QTimer>
#include <QTextStream>

#include <csignal>
#include <fcntl.h>
#include <sys/signalfd.h>
#include <sys/socket.h>
#include <unistd.h>

using uke::refresh::Mode;
using namespace Qt::StringLiterals;

namespace {
const QString doctor = u"/usr/bin/kscreen-doctor"_s;
const QString mpvPath = u"/usr/bin/mpv"_s;

struct Panel {
    QString connector;
    std::string current;
    std::vector<Mode> modes;
};

QByteArray screen(const QStringList &arguments)
{
    QProcess process;
    process.setChildProcessModifier([] {
        sigset_t mask;
        sigemptyset(&mask);
        sigaddset(&mask, SIGINT);
        sigaddset(&mask, SIGTERM);
        sigprocmask(SIG_UNBLOCK, &mask, nullptr);
    });
    process.setProgram(doctor);
    process.setArguments(arguments);
    process.start();
    if (!process.waitForStarted(2000) || !process.waitForFinished(4000)) {
        process.kill();
        process.waitForFinished(1000);
        throw QStringLiteral("KScreen did not answer within its deadline");
    }
    if (process.exitStatus() != QProcess::NormalExit || process.exitCode() != 0)
        throw QStringLiteral("KScreen rejected the requested operation");
    return process.readAllStandardOutput();
}

bool token(const QString &value)
{
    if (value.isEmpty() || value.size() > 32)
        return false;
    for (const auto character : value) {
        const auto c = character.unicode();
        if (!(c >= '0' && c <= '9'))
            return false;
    }
    return true;
}

Panel readPanel()
{
    const auto root = QJsonDocument::fromJson(screen({u"-j"_s})).object();
    Panel panel;
    for (const auto &entry : root.value(u"outputs"_s).toArray()) {
        const auto output = entry.toObject();
        const QString name = output.value(u"name"_s).toString();
        if (output.value(u"type"_s).toInt() != 7 || !name.startsWith(u"DSI-"_s)
            || !token(name.mid(4)) || !output.value(u"connected"_s).toBool()
            || !output.value(u"enabled"_s).toBool())
            continue;
        if (!panel.connector.isEmpty())
            throw QStringLiteral("More than one enabled Uke internal display");
        panel.connector = name;
        panel.current = output.value(u"currentModeId"_s).toString().toStdString();
        for (const auto &entryMode : output.value(u"modes"_s).toArray()) {
            const auto mode = entryMode.toObject();
            const auto id = mode.value(u"id"_s).toString();
            const auto size = mode.value(u"size"_s).toObject();
            if (token(id))
                panel.modes.push_back({id.toStdString(), size.value(u"width"_s).toInt(),
                                       size.value(u"height"_s).toInt(),
                                       mode.value(u"refreshRate"_s).toDouble()});
        }
    }
    if (panel.connector.isEmpty())
        throw QStringLiteral("No enabled Uke internal display");
    return panel;
}

Mode findMode(const Panel &panel, const std::string &id)
{
    for (const auto &mode : panel.modes) {
        if (mode.id == id && mode.width > 0 && mode.height > 0 && mode.hz > 0)
            return mode;
    }
    throw QStringLiteral("The previously observed KScreen mode is unavailable");
}

QJsonObject identity(const Mode &mode)
{
    return {{u"id"_s, QString::fromStdString(mode.id)}, {u"width"_s, mode.width},
            {u"height"_s, mode.height}, {u"hz"_s, mode.hz}};
}

void switchMode(const Panel &before, const Mode &target)
{
    (void)screen({u"output.%1.mode.%2"_s.arg(before.connector, QString::fromStdString(target.id))});
    const auto observation = readPanel();
    if (observation.connector != before.connector || observation.current != target.id)
        throw QStringLiteral("KScreen did not confirm the requested mode");
}

class Session {
public:
    explicit Session(QString journal) : path(std::move(journal)) {}

    void recover()
    {
        if (!QFile::exists(path))
            return;
        QFile file(path);
        if (!file.open(QIODevice::ReadOnly) || file.size() > 4096)
            throw QStringLiteral("Cannot read the previous refresh transaction");
        const auto record = QJsonDocument::fromJson(file.readAll()).object();
        const auto panel = readPanel();
        if (record.value(u"connector"_s).toString() != panel.connector)
            throw QStringLiteral("The previous refresh transaction belongs to another output");
        const auto current = identity(findMode(panel, panel.current));
        if (current == record.value(u"applied"_s).toObject()
            || current == record.value(u"prior"_s).toObject()) {
            const auto previous = record.value(u"baseline"_s).toObject();
            const auto &mode = findMode(panel, previous.value(u"id"_s).toString().toStdString());
            if (identity(mode) != previous)
                throw QStringLiteral("The original timing changed while the refresh session was stopped");
            if (current != previous)
                switchMode(panel, mode);
        }
        clear();
    }

    void start()
    {
        recover();
        const auto panel = readPanel();
        name = panel.connector;
        original = findMode(panel, panel.current);
        latest = original;
    }

    void update(std::optional<double> fps, bool idle)
    {
        const auto panel = readPanel();
        const auto &observed = findMode(panel, panel.current);
        if (panel.connector != name || identity(observed) != identity(latest)) {
            clear();
            throw QStringLiteral("The display setting changed outside the refresh session");
        }
        if (identity(findMode(panel, original.id)) != identity(original))
            throw QStringLiteral("The original timing is no longer available");
        const auto *best = uke::refresh::choose(panel.modes, original, fps, idle);
        const auto &target = best ? *best : original;
        if (target.id == latest.id)
            return;

        // Record before submitting so a surviving session can recover a completed modeset.
        QSaveFile file(path);
        const auto record = QJsonDocument(QJsonObject{{u"connector"_s, name},
                   {u"baseline"_s, identity(original)}, {u"applied"_s, identity(target)},
                   {u"prior"_s, identity(latest)}}).toJson(QJsonDocument::Compact);
        if (!file.open(QIODevice::WriteOnly) || file.write(record) != record.size() || !file.commit())
            throw QStringLiteral("Cannot record the refresh transaction");
        switchMode(panel, target);
        latest = target;
        if (target.id == original.id)
            clear();
    }

    void stop() { recover(); }

    const QString &connector() const { return name; }

private:
    void clear()
    {
        if (QFile::exists(path) && !QFile::remove(path))
            throw QStringLiteral("Cannot release the previous refresh transaction");
    }

    QString path;
    QString name;
    Mode original;
    Mode latest;
};

bool boardSupported()
{
    QFile file(u"/proc/device-tree/compatible"_s);
    return file.open(QIODevice::ReadOnly) && file.read(1024).split('\0').contains("xiaomi,uke");
}

void report(const QString &message)
{
    QTextStream(stderr) << message << Qt::endl;
}
}

int main(int argc, char **argv)
{
    if (getuid() == 0 || !boardSupported() || qEnvironmentVariableIsEmpty("WAYLAND_DISPLAY")) {
        report(u"Run content refresh as the active POCO Pad X1 Wayland user"_s);
        return 1;
    }
    sigset_t signalMask;
    sigemptyset(&signalMask);
    sigaddset(&signalMask, SIGINT);
    sigaddset(&signalMask, SIGTERM);
    if (sigprocmask(SIG_BLOCK, &signalMask, nullptr) != 0)
        return 1;
    QGuiApplication app(argc, argv);
    const auto arguments = app.arguments();
    const bool playback = arguments.size() >= 3 && arguments[1] == u"play"_s;
    const bool idleOnly = arguments.size() == 2 && arguments[1] == u"idle"_s;
    const bool restore = arguments.size() == 2 && arguments[1] == u"restore"_s;
    if (!playback && !idleOnly && !restore) {
        report(u"Usage: ukectl display content-refresh idle | play FILE... | restore"_s);
        return 64;
    }

    const QString runtime = qEnvironmentVariable("XDG_RUNTIME_DIR");
    const QFileInfo directory(runtime);
    if (runtime.isEmpty() || !directory.isDir() || directory.ownerId() != getuid()
        || (directory.permissions() & (QFileDevice::ReadGroup | QFileDevice::WriteGroup
                                       | QFileDevice::ReadOther | QFileDevice::WriteOther))) {
        report(u"A private session runtime directory is required"_s);
        return 1;
    }
    QLockFile lock(runtime + u"/uke-content-refresh.lock"_s);
    lock.setStaleLockTime(0);
    if (!lock.tryLock()) {
        report(u"A content refresh session is already active"_s);
        return 1;
    }

    const int signalFd = signalfd(-1, &signalMask, SFD_CLOEXEC | SFD_NONBLOCK);
    if (signalFd < 0)
        return 1;
    const QSocketNotifier notification(signalFd, QSocketNotifier::Read);

    Session session(runtime + u"/uke-content-refresh.json"_s);
    try {
        if (restore) {
            session.recover();
            return 0;
        }
        session.start();
    } catch (const QString &error) {
        report(error);
        return 1;
    }

    QLocalSocket ipc;
    QProcess player;
    QTimer playerDeadline;
    playerDeadline.setSingleShot(true);
    QTimer update;
    update.setSingleShot(true);
    QMap<qint64, QJsonValue> playing;
    bool idle = false;
    QObject::connect(&notification, &QSocketNotifier::activated, &app, [&] { app.quit(); });
    QObject::connect(&update, &QTimer::timeout, &app, [&] {
        std::optional<double> fps;
        const auto displays = playing.value(4).toArray();
        const auto output = playing.value(5).toObject();
        if (playing.value(2).isBool() && !playing.value(2).toBool()
            && playing.value(3).toBool() && displays.size() == 1
            && displays[0].toString() == session.connector() && output.value(u"w"_s).toInt() > 0)
            fps = playing.value(1).toDouble();
        try {
            session.update(fps, idle && !fps);
        } catch (const QString &error) {
            report(error);
            app.exit(1);
        }
    });

    auto *idleness = KIdleTime::instance();
    const int idleEvent = idleness->addIdleTimeout(15000);
    QObject::connect(idleness, &KIdleTime::timeoutReached, &app, [&](int number, int) {
        if (number == idleEvent) {
            idle = true;
            idleness->catchNextResumeEvent();
            update.start(0);
        }
    });
    QObject::connect(idleness, &KIdleTime::resumingFromIdle, &app, [&] {
        idle = false;
        update.start(0);
    });

    if (playback) {
        if (!QFileInfo(mpvPath).isExecutable()) {
            report(u"Fedora mpv is required for playback"_s);
            return 1;
        }
        int descriptors[2];
        if (socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, descriptors) != 0) {
            report(u"Cannot create the private mpv connection"_s);
            return 1;
        }
        if (!ipc.setSocketDescriptor(descriptors[0])) {
            close(descriptors[0]);
            close(descriptors[1]);
            report(u"Cannot activate the private mpv connection"_s);
            return 1;
        }
        QObject::connect(&playerDeadline, &QTimer::timeout, &app, [&] {
            report(u"mpv did not supply playback timing"_s);
            app.exit(1);
        });
        QObject::connect(&ipc, &QLocalSocket::readyRead, &app, [&] {
            while (ipc.canReadLine()) {
                const auto event = QJsonDocument::fromJson(ipc.readLine(65536)).object();
                if (event.value(u"event"_s).toString() != u"property-change"_s)
                    continue;
                const int id = event.value(u"id"_s).toInt();
                if (id >= 1 && id <= 5) {
                    playerDeadline.stop();
                    playing.insert(id, event.value(u"data"_s));
                }
            }
            if (ipc.bytesAvailable() >= 65536) {
                report(u"mpv sent an oversized timing event"_s);
                app.exit(1);
            }
            update.start(600);
        });
        QObject::connect(&ipc, &QLocalSocket::disconnected, &app, [&] {
            playing.clear();
            update.start(0);
        });
        QObject::connect(&player, &QProcess::errorOccurred, &app, [&](QProcess::ProcessError error) {
            if (error == QProcess::FailedToStart)
                app.exit(1);
        });
        QObject::connect(&player, &QProcess::finished, &app, [&](int code, QProcess::ExitStatus status) {
            app.exit(status == QProcess::NormalExit ? code : 1);
        });
        const int childDescriptor = descriptors[1];
        player.setChildProcessModifier([&, childDescriptor] {
            sigprocmask(SIG_UNBLOCK, &signalMask, nullptr);
            if (fcntl(childDescriptor, F_SETFD, 0) == -1)
                _exit(125);
        });
        player.setProcessChannelMode(QProcess::ForwardedChannels);
        player.start(mpvPath, QStringList{u"--fullscreen"_s, u"--fs-screen-name="_s + session.connector(),
                     u"--input-ipc-client=fd://"_s + QString::number(childDescriptor),
                     u"--"_s} + arguments.mid(2));
        const bool started = player.waitForStarted(3000);
        close(childDescriptor);
        if (!started) {
            report(u"Cannot start mpv"_s);
            return 1;
        }

        const QStringList properties{u"container-fps"_s, u"pause"_s, u"fullscreen"_s,
                                     u"display-names"_s, u"video-out-params"_s};
        for (int index = 0; index < properties.size(); ++index)
            ipc.write(QJsonDocument(QJsonObject{{u"command"_s,
                QJsonArray{u"observe_property"_s, index + 1, properties[index]}}})
                .toJson(QJsonDocument::Compact) + '\n');
        playerDeadline.start(5000);
    }

    int result = app.exec();
    idleness->removeIdleTimeout(idleEvent);
    idleness->stopCatchingResumeEvent();
    if (player.state() != QProcess::NotRunning) {
        player.terminate();
        if (!player.waitForFinished(800)) {
            player.kill();
            player.waitForFinished(1000);
        }
    }
    try {
        session.stop();
    } catch (const QString &error) {
        report(error);
        result = 1;
    }
    close(signalFd);
    return result;
}
