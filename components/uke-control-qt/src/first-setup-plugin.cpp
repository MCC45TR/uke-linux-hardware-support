// SPDX-License-Identifier: MIT
#include "first-setup-face.hpp"
#include "first-setup-apps.hpp"
#include <QGuiApplication>
#include <QInputMethod>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQmlExtensionPlugin>
#include <QQmlProperty>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSocketNotifier>
#include <QTimer>
#include <QVariantMap>
#include <algorithm>
#include <memory>
#include <pwquality.h>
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

QQuickItem *wizardSteps(QQuickItem *item) {
    const auto *context = qmlContext(item);
    if (context && context->objectForName(QStringLiteral("stepsComponent")) == item) return item;
    for (auto *child : item->childItems()) {
        if (auto *steps = wizardSteps(child)) return steps;
    }
    return nullptr;
}
}

class FaceSetupRequest : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool available READ available CONSTANT)
public:
    bool available() const {
        const auto *setup = getpwnam("plasma-setup");
        return setup && setup->pw_uid > 0 && setup->pw_uid < 1000 &&
            setup->pw_uid == getuid() && first_setup::unfinished() &&
            first_setup::globalsPath() == QStringLiteral("/run/plasma-setup/.config/kdeglobals");
    }
    Q_INVOKABLE bool save(const QString &account) {
        return available() && first_setup::setFaceRequest(first_setup::globalsPath(), account);
    }
};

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

    Q_INVOKABLE int passwordStrength(const QString &password) const {
        QByteArray bytes = password.toUtf8();
        const std::unique_ptr<pwquality_settings_t, decltype(&pwquality_free_settings)> settings(
            pwquality_default_settings(), pwquality_free_settings);
        int score = 0;
        if (settings && !bytes.contains('\0') &&
            pwquality_set_int_value(settings.get(), PWQ_SETTING_MIN_LENGTH, 12) == 0) {
            score = std::max(0, pwquality_check(settings.get(), bytes.constData(), nullptr, nullptr, nullptr));
        }
        explicit_bzero(bytes.data(), bytes.size());
        return score;
    }

    Q_INVOKABLE void refresh() {
        checkReadiness(false);
    }

    Q_INVOKABLE void approveBoot() {
        if (report.value("canApprove").toBool()) checkReadiness(true);
    }

private:
    void checkReadiness(bool approve) {
        using namespace first_setup;
        if (checking() || pending()) return;
        statusFd = connectToSetup(first_setup::socketName);
        const char *message = approve ? bootApprovalRequest : readinessRequest;
        if (statusFd < 0 || send(statusFd, message, sizeof readinessRequest, MSG_NOSIGNAL)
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
        deadline.start(approve ? 30000 : readinessTimeoutMs);
        Q_EMIT requirementsChanged();
    }

public:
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
        const auto recoveryLength = recovery.toUcs4().size();
        if (pending() || checking() || !available() || recoveryLength < 12 ||
            recoveryLength > 24 || account.isEmpty() || account.size() > 4096) return false;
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
    Q_PROPERTY(QStringList applicationNames READ applicationNames CONSTANT)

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
    QStringList applicationNames() const {
        QStringList names;
        for (const auto &application : first_setup::applications)
            names.push_back(QString::fromUtf8(application.name));
        return names;
    }

    Q_INVOKABLE bool install(int selection) {
        using namespace first_setup;
        if (busy() || !available() || selection < 1 ||
            !validApplicationSelection(static_cast<unsigned>(selection))) return false;
        fd = connectToSetup(appsSocketName);
        const auto message = encodeApplicationSelection(static_cast<std::uint32_t>(selection));
        if (fd < 0 || send(fd, message.data(), message.size(), MSG_NOSIGNAL) != ssize_t(message.size())) {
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
            case 'D': currentStage = 6; break;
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
    void initializeEngine(QQmlEngine *engine, const char *) override {
        if (QCoreApplication::applicationName() != QStringLiteral("plasma-setup")) return;
        auto *appEngine = qobject_cast<QQmlApplicationEngine *>(engine);
        if (!appEngine) return;
        connect(appEngine, &QQmlApplicationEngine::objectCreated, this, [](QObject *object) {
            auto *window = qobject_cast<QQuickWindow *>(object);
            if (!window) return;
            const auto *windowContext = qmlContext(window);
            auto *wizard = windowContext ?
                qobject_cast<QQuickItem *>(windowContext->objectForName(QStringLiteral("wizard"))) : nullptr;
            if (!wizard) return;
            // The stock wizard keeps the wallpaper and the card in separate items.
            auto *steps = wizardSteps(wizard);
            if (!steps) return;
            const auto *inputMethod = QGuiApplication::inputMethod();
            const auto adjust = [window, steps, inputMethod] {
                const QRectF keyboard = inputMethod->keyboardRectangle();
                const qreal inset = inputMethod->isVisible() && !keyboard.isEmpty()
                    ? std::clamp(window->height() - keyboard.top(), qreal{0}, qreal(window->height())) : 0;
                QQmlProperty::write(steps, QStringLiteral("anchors.bottomMargin"), inset);
            };
            connect(inputMethod, &QInputMethod::keyboardRectangleChanged, steps, adjust);
            connect(inputMethod, &QInputMethod::visibleChanged, steps, adjust);
            connect(window, &QWindow::heightChanged, steps, adjust);
            adjust();
        });
    }
    void registerTypes(const char *uri) override {
        qmlRegisterType<FaceSetupRequest>(uri, 1, 0, "FaceSetupRequest");
        qmlRegisterType<DiskEnrollment>(uri, 1, 0, "DiskEnrollment");
        qmlRegisterType<QuickApplications>(uri, 1, 0, "QuickApplications");
    }
};
#include "first-setup-plugin.moc"
