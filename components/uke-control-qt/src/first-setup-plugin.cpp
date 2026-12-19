// SPDX-License-Identifier: MIT
#include "first-setup.hpp"
#include "first-setup-apps.hpp"
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlExtensionPlugin>
#include <QSocketNotifier>
#include <QTimer>
#include <QVariantMap>
#include <qqml.h>

namespace {
template<size_t N>
int connectToSetup(const char (&name)[N]) {
    using namespace first_setup;
    sockaddr_un addr{};
    addr.sun_family = AF_UNIX;
    memcpy(addr.sun_path, name, N);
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
        statusFd = connectToSetup(first_setup::socketName);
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
        int sock = connectToSetup(first_setup::socketName);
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

class QuickApplications : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool available READ available CONSTANT)
    Q_PROPERTY(bool busy READ busy NOTIFY changed)
    Q_PROPERTY(int stage READ stage NOTIFY changed)
    Q_PROPERTY(int installed READ installed NOTIFY changed)

    int fd = -1;
    QSocketNotifier *watcher = nullptr;
    int currentStage = 0;
    int installedMask = 0;
    int requestedMask = 0;

    void finish(int result) {
        if (watcher) {
            watcher->setEnabled(false);
            watcher->deleteLater();
            watcher = nullptr;
        }
        if (fd >= 0) close(fd);
        fd = -1;
        currentStage = result;
        Q_EMIT changed();
    }
public:
    ~QuickApplications() override {
        if (watcher) watcher->setEnabled(false);
        if (fd >= 0) close(fd);
    }
    bool available() const {
        return first_setup::unfinished() && !access(first_setup::appsSocketName, W_OK);
    }
    bool busy() const { return fd >= 0; }
    int stage() const { return currentStage; }
    int installed() const { return installedMask; }

    Q_INVOKABLE bool install(int selection) {
        using namespace first_setup;
        if (busy() || !available() || selection < 1 ||
            !validApplicationSelection(static_cast<unsigned>(selection))) return false;
        fd = connectToSetup(appsSocketName);
        const char message = static_cast<char>(selection);
        if (fd < 0 || send(fd, &message, 1, MSG_NOSIGNAL) != 1) {
            finish(4);
            return false;
        }
        requestedMask = selection;
        currentStage = 1;
        watcher = new QSocketNotifier(fd, QSocketNotifier::Read, this);
        connect(watcher, &QSocketNotifier::activated, this, [this] {
            char state = 0;
            const ssize_t size = recv(fd, &state, 1, MSG_TRUNC);
            if (size < 0 && (errno == EINTR || errno == EAGAIN)) return;
            if (size != 1) {
                finish(4);
                return;
            }
            switch (state) {
            case 'R': currentStage = 1; break;
            case 'I': currentStage = 2; break;
            case 'S':
                installedMask |= requestedMask;
                finish(3);
                return;
            case 'B':
                finish(5);
                return;
            default:
                finish(4);
                return;
            }
            Q_EMIT changed();
        });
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
        qmlRegisterType<QuickApplications>(uri, 1, 0, "QuickApplications");
    }
};
#include "first-setup-plugin.moc"
