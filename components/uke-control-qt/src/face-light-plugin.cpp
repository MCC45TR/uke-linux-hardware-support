// SPDX-License-Identifier: MIT
#include "face-light-settings.hpp"
#include <KConfigLoader>
#include <KConfigPropertyMap>
#include <KSharedConfig>
#include <QCoreApplication>
#include <QFile>
#include <QLocalServer>
#include <QLocalSocket>
#include <QPointer>
#include <QProcess>
#include <QQmlExtensionPlugin>
#include <qqml.h>
#include <QTimer>
#include <sys/socket.h>
#include <unistd.h>

class FaceLight : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool internal READ internal WRITE setInternal NOTIFY internalChanged)
    Q_PROPERTY(int level READ level NOTIFY levelChanged)
    Q_PROPERTY(QString background READ background CONSTANT)
    Q_PROPERTY(QObject *properties READ properties CONSTANT)

    QLocalServer server;
    QPointer<QLocalSocket> active;
    QPointer<QProcess> boost;
    QTimer deadline;
    QString wallpaper;
    KConfigPropertyMap *options = nullptr;
    bool builtIn = false, permitted = false, allowBoost = false, restoring = false;
    int value = 0, updates = 0;

    static bool worker(QLocalSocket *client)
    {
        ucred peer{};
        socklen_t size = sizeof(peer);
        if (getsockopt(client->socketDescriptor(), SOL_SOCKET, SO_PEERCRED, &peer, &size)
            || size != sizeof(peer) || peer.uid != getuid() || peer.pid <= 1)
            return false;
        const auto prefix = QStringLiteral("/proc/%1/").arg(peer.pid);
        QFile status(prefix + "status"), args(prefix + "cmdline");
        if (!status.open(QIODevice::ReadOnly) || !args.open(QIODevice::ReadOnly))
            return false;
        const auto fields = args.read(512).split('\0');
        return fields.size() >= 3 && fields.at(0) == "/usr/libexec/kscreenlocker_worker"
            && fields.at(1) == "kde-face"
            && status.read(4096).split('\n').contains("PPid:\t" + QByteArray::number(getpid()));
    }

    void startBoost()
    {
        if (boost || value != 2 || !allowBoost || !active) return;
        // The helper holds the original level until stdin closes, even if
        // the greeter exits. Never race that restore with another boost.
        auto *child = new QProcess;
        boost = child;
        connect(child, &QProcess::finished, child, &QObject::deleteLater);
        connect(child, &QProcess::finished, this, [this, child] {
            if (boost != child) return;
            boost = nullptr;
            const bool released = restoring;
            restoring = false;
            if (released) startBoost();
        });
        connect(child, &QProcess::errorOccurred, child, [child](auto error) {
            if (error == QProcess::FailedToStart) child->deleteLater();
        });
        connect(child, &QProcess::errorOccurred, this, [this, child](auto error) {
            if (error == QProcess::FailedToStart && boost == child) {
                boost = nullptr;
                restoring = false;
            }
        });
        child->start(QStringLiteral("/usr/libexec/uke-control-qt/face-brightness"), {});
    }

    void apply(int next)
    {
        if (value == next) return;
        value = next;
        if (boost && value != 2 && !restoring) {
            restoring = true;
            boost->closeWriteChannel();
        }
        startBoost();
        Q_EMIT levelChanged();
    }

    void reset()
    {
        deadline.stop();
        if (auto *client = active.data()) {
            active = nullptr;
            client->abort();
            client->deleteLater();
        }
        apply(0);
    }

    void consume()
    {
        if (!active) return;
        for (unsigned char level : active->read(5)) {
            if (++updates > 4 || level > 2) {
                reset();
                return;
            }
            apply(level);
        }
    }

    void accept()
    {
        while (auto *client = server.nextPendingConnection()) {
            if (active || !worker(client)) {
                client->abort();
                client->deleteLater();
                continue;
            }
            active = client;
            updates = 0;
            client->setReadBufferSize(5);
            deadline.start(18000);
            connect(client, &QLocalSocket::readyRead, this, &FaceLight::consume);
            connect(client, &QLocalSocket::disconnected, this, [this, client] {
                if (active == client) reset();
            });
            consume();
        }
    }

public:
    FaceLight()
    {
        auto config = KSharedConfig::openConfig(QStringLiteral("kscreenlockerrc"), KConfig::NoGlobals);
        const auto prefs = config->group("UkeFaceLight");
        permitted = uq::light::enabled(*config)
            && QCoreApplication::applicationFilePath() == "/usr/libexec/kscreenlocker_greet";
        allowBoost = prefs.readEntry("Boost", false);
        deadline.setSingleShot(true);
        connect(&deadline, &QTimer::timeout, this, &FaceLight::reset);
        connect(&server, &QLocalServer::newConnection, this, &FaceLight::accept);
        server.setSocketOptions(QLocalServer::UserAccessOption);
        // Only load the distribution's built-in backgrounds from fixed paths.
        wallpaper = prefs.readEntry("PreviousPlugin", QString());
        if (wallpaper.isEmpty()) wallpaper = QStringLiteral("org.kde.image");
        if (wallpaper != "org.kde.image" && wallpaper != "org.kde.color" && wallpaper != "org.kde.slideshow") {
            wallpaper.clear();
            return;
        }
        const auto group = config->group("Greeter").group("Wallpaper").group(wallpaper);
        QFile xml(QStringLiteral("/usr/share/plasma/wallpapers/%1/contents/config/main.xml").arg(wallpaper));
        auto *loader = new KConfigLoader(group, &xml, this);
        options = new KConfigPropertyMap(loader, this);
        if (wallpaper == "org.kde.image" && !group.hasKey("ForceImageAnimation"))
            options->insert(QStringLiteral("ForceImageAnimation"), true);
    }
    ~FaceLight() override { reset(); }
    int level() const { return value; }
    bool internal() const { return builtIn; }
    QString background() const { return wallpaper; }
    QObject *properties() const { return options; }
    void setInternal(bool state)
    {
        if (builtIn == state) return;
        builtIn = state;
        if (permitted && builtIn) {
            server.listen(QStringLiteral("/run/user/%1/uke-fill-%2.sock").arg(getuid()).arg(getpid()));
        } else {
            server.close();
            reset();
        }
        Q_EMIT internalChanged();
    }
Q_SIGNALS:
    void levelChanged();
    void internalChanged();
};

class FaceLightPlugin : public QQmlExtensionPlugin {
    Q_OBJECT
    Q_PLUGIN_METADATA(IID QQmlExtensionInterface_iid)
public:
    void registerTypes(const char *uri) override { qmlRegisterType<FaceLight>(uri, 1, 0, "FaceLight"); }
};
#include "face-light-plugin.moc"
