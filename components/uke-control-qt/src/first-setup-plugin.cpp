// SPDX-License-Identifier: MIT
#include "first-setup.hpp"
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlExtensionPlugin>
#include <QSocketNotifier>
#include <QTimer>
#include <QVariantMap>
#include <qqml.h>

namespace {
int connectToEnrollment() {
    using namespace first_setup;
    sockaddr_un addr{};
    addr.sun_family = AF_UNIX;
    memcpy(addr.sun_path, socketName, sizeof(socketName));
    int sock = socket(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
    if (sock < 0) return -1;
    if (::connect(sock, reinterpret_cast<sockaddr *>(&addr), sizeof(addr)) || !peer(sock, 0)) {
        close(sock);
        return -1;
    }
    return sock;
}

bool sendPassword(int sock, const QString &password, int maximum) {
    QByteArray bytes = password.toUtf8();
    const bool sent = !bytes.isEmpty() && bytes.size() <= maximum &&
        !bytes.contains('\0') && send(sock, bytes.constData(), bytes.size(), MSG_NOSIGNAL) == bytes.size();
    explicit_bzero(bytes.data(), bytes.size());
    return sent;
}
}

class DiskEnrollment : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool available READ available CONSTANT)
    Q_PROPERTY(bool pending READ pending NOTIFY changed)
    Q_PROPERTY(QVariantMap requirements READ requirements NOTIFY requirementsChanged)
    Q_PROPERTY(bool checking READ checking NOTIFY requirementsChanged)
    int fd = -1;
    int statusFd = -1;
    QTimer timer;
    QTimer deadline;
    QSocketNotifier *watcher = nullptr;
    QVariantMap report;

    void finishStatus(QVariantMap result = {}) {
        if (watcher) {
            watcher->setEnabled(false);
            watcher->deleteLater();
            watcher = nullptr;
        }
        if (statusFd >= 0) close(statusFd);
        statusFd = -1;
        deadline.stop();
        report = std::move(result);
        Q_EMIT requirementsChanged();
    }

public:
    DiskEnrollment() {
        timer.setInterval(1000);
        connect(&timer, &QTimer::timeout, this, [this] {
            if (fd >= 0 && !first_setup::stillOpen(fd, 0)) cancel();
        });
        deadline.setSingleShot(true);
        connect(&deadline, &QTimer::timeout, this, [this] { finishStatus(); });
    }
    ~DiskEnrollment() override {
        if (watcher) watcher->setEnabled(false);
        if (statusFd >= 0) close(statusFd);
        if (fd >= 0) close(fd);
    }
    bool available() const {
        return first_setup::pending() && !access(first_setup::socketName, W_OK);
    }
    bool pending() const { return fd >= 0; }
    bool checking() const { return statusFd >= 0; }
    QVariantMap requirements() const { return report; }

    Q_INVOKABLE void refresh() {
        using namespace first_setup;
        if (checking() || pending()) return;
        statusFd = connectToEnrollment();
        if (statusFd < 0 || send(statusFd, readinessRequest, sizeof readinessRequest, MSG_NOSIGNAL)
                            != sizeof readinessRequest) {
            finishStatus();
            return;
        }
        watcher = new QSocketNotifier(statusFd, QSocketNotifier::Read, this);
        connect(watcher, &QSocketNotifier::activated, this, [this] {
            char buffer[2048];
            const ssize_t size = recv(statusFd, buffer, sizeof buffer, MSG_TRUNC);
            if (size < 0 && (errno == EAGAIN || errno == EINTR)) return;
            if (size <= 0 || size >= static_cast<ssize_t>(sizeof buffer)) {
                finishStatus();
                return;
            }
            finishStatus(QJsonDocument::fromJson(QByteArray(buffer, size)).object().toVariantMap());
        });
        deadline.start(readinessTimeoutMs);
        Q_EMIT requirementsChanged();
    }

    Q_INVOKABLE void cancel() {
        if (fd >= 0) close(fd);
        fd = -1;
        timer.stop();
        Q_EMIT changed();
    }

    Q_INVOKABLE bool request(const QString &confirmation) {
        return request(confirmation, confirmation);
    }

    Q_INVOKABLE bool request(const QString &recovery, const QString &account) {
        using namespace first_setup;
        const bool shortAccount = recovery == account && report.value("recoveryMinimum").toInt() == 6;
        const int minimum = shortAccount ? 6 : 12;
        if (pending() || checking() || !available() || recovery.size() < minimum ||
            recovery.size() > 511 || account.isEmpty() || account.size() > 4096) return false;
        int sock = connectToEnrollment();
        if (sock < 0) return false;
        const bool sent = send(sock, separatePasswords, sizeof separatePasswords, MSG_NOSIGNAL)
                              == sizeof separatePasswords &&
                          sendPassword(sock, account, 4096) && sendPassword(sock, recovery, 511);
        char response = 0;
        if (!sent || !ready(sock, readinessTimeoutMs) ||
            recv(sock, &response, 1, MSG_TRUNC) != 1 || response != '1') {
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
    void requirementsChanged();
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
