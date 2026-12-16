// SPDX-License-Identifier: MIT
// The wizard sends only the explicit disk enrollment confirmation. The
// account-creation and login flows remain entirely owned by Fedora.
#include "first-setup.hpp"
#include <QQmlExtensionPlugin>
#include <QTimer>
#include <qqml.h>

class DiskEnrollment : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool available READ available CONSTANT)
    Q_PROPERTY(bool pending READ pending NOTIFY changed)
    int fd = -1;
    QTimer timer;
public:
    DiskEnrollment() {
        timer.setInterval(1000);
        connect(&timer, &QTimer::timeout, this, [this] {
            if (fd >= 0 && !first_setup::stillOpen(fd, 0)) cancel();
        });
    }
    ~DiskEnrollment() override { if (fd >= 0) close(fd); }
    bool available() const {
        return first_setup::pending() && !access(first_setup::socketName, W_OK);
    }
    bool pending() const { return fd >= 0; }
    Q_INVOKABLE void cancel() {
        if (fd >= 0) close(fd);
        fd = -1;
        timer.stop();
        Q_EMIT changed();
    }
    Q_INVOKABLE bool request(const QString &confirmation) {
        using namespace first_setup;
        if (fd >= 0 || !available() || confirmation.size() < 12 ||
            confirmation.size() > 511 || confirmation.contains(QChar::Null)) return false;
        sockaddr_un addr{};
        addr.sun_family = AF_UNIX;
        memcpy(addr.sun_path, socketName, sizeof(socketName));
        int sock = socket(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0);
        if (sock < 0) return false;
        if (::connect(sock, reinterpret_cast<sockaddr *>(&addr), sizeof(addr)) || !peer(sock, 0)) {
            close(sock);
            return false;
        }
        QByteArray bytes = confirmation.toUtf8();
        bool sent = bytes.size() <= 511 &&
            send(sock, bytes.constData(), bytes.size(), MSG_NOSIGNAL) == bytes.size();
        explicit_bzero(bytes.data(), bytes.size());
        char response = 0;
        if (!sent || !ready(sock, 3000) || recv(sock, &response, 1, MSG_TRUNC) != 1 || response != '1') {
            close(sock);
            return false;
        }
        fd = sock;
        timer.start();
        Q_EMIT changed();
        return true;
    }
Q_SIGNALS:
    void changed();
};

class SetupPlugin : public QQmlExtensionPlugin {
    Q_OBJECT
    Q_PLUGIN_METADATA(IID QQmlExtensionInterface_iid)
public:
    void registerTypes(const char *uri) override {
        qmlRegisterType<DiskEnrollment>(uri, 1, 0, "DiskEnrollment");
    }
};
#include "first-setup-plugin.moc"
