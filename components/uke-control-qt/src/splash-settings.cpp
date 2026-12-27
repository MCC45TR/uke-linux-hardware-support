// SPDX-License-Identifier: MIT
#include "splash-settings.hpp"
#include <QFileInfo>

namespace uq {
namespace {
const QString helper = QStringLiteral("/usr/libexec/uke-splashctl");
const QString reboot = QStringLiteral("/usr/bin/uke-control");
const QString pkexec = QStringLiteral("/usr/bin/pkexec");
const QVariantMap defaults{
    {"profile","normal"}, {"logo","auto"}, {"accent","blue"}, {"bar","line"},
    {"motion","1"}, {"large","0"}, {"contrast","0"}, {"battery","0"},
    {"stages","1"}, {"percent","1"}, {"kernel","0"}, {"slot","0"},
    {"errors","1"}, {"fade","1"}
};
bool valid(const QVariantMap &values) {
    if (values.keys() != defaults.keys()) return false;
    static const QMap<QString, QStringList> enums{
        {"profile", {"simple","normal","technical"}}, {"logo", {"auto","fedora"}},
        {"accent", {"blue","teal","violet"}}, {"bar", {"line","dots"}}
    };
    for (auto it = values.cbegin(); it != values.cend(); ++it)
        if (!enums.value(it.key(), {"0","1"}).contains(it.value().toString())) return false;
    return true;
}
}

QVariantMap SplashSettings::parse(const QByteArray &bytes) {
    if (bytes.size() > 4096) return {};
    QVariantMap values;
    for (const auto &line : bytes.split('\n')) {
        if (line.isEmpty()) continue;
        const int sep = line.indexOf('=');
        const auto key = QString::fromLatin1(line.left(sep));
        if (sep <= 0 || values.contains(key)) return {};
        values.insert(key, QString::fromLatin1(line.mid(sep + 1)));
    }
    return valid(values) ? values : QVariantMap{};
}

SplashSettings::SplashSettings(bool simulation, bool restricted)
    : simulation_(simulation), restricted_(simulation || restricted), preferences_(defaults) {
    connect(&process_, &QProcess::finished, this, [this](int code, QProcess::ExitStatus status) {
        finish(code == 0 && status == QProcess::NormalExit);
    });
    connect(&process_, &QProcess::errorOccurred, this, [this](QProcess::ProcessError e) {
        // Defer chained reads until QProcess finishes cleaning up a failed start.
        if (e == QProcess::FailedToStart)
            QMetaObject::invokeMethod(this, [this] { finish(false); }, Qt::QueuedConnection);
    });
}

bool SplashSettings::canRestart(const QString &target) const {
    if (restricted_ || !QFileInfo(reboot).isExecutable() || !QFileInfo(pkexec).isExecutable()) return false;
    if (target == "recovery") return QFileInfo(QStringLiteral("/usr/bin/uke-recoveryctl")).isExecutable();
    return target == "bootloader" && QFileInfo(QStringLiteral("/usr/bin/systemctl")).isExecutable();
}

void SplashSettings::run(Operation op, const QStringList &arguments) {
    operation_ = op;
    emit changed();
    if (op == Write || op == Restart) process_.run(pkexec, arguments, 0);
    else process_.run(helper, arguments, op == Result ? 2048 : 4096, 5000);
}

void SplashSettings::refresh() {
    if (simulation_ || busy()) return;
    message_.clear();
    result_.clear();
    ready_ = false;
    if (!QFileInfo(helper).isExecutable()) {
        message_ = QStringLiteral("unavailable");
        emit changed();
        return;
    }
    run(Read, {"show"});
}

void SplashSettings::apply(const QVariantMap &draft) {
    if (!writable() || busy() || !valid(draft) || draft == preferences_) return;
    requested_ = draft;
    QStringList args{"--disable-internal-agent", helper, "set"};
    for (auto it = draft.cbegin(); it != draft.cend(); ++it)
        args << it.key() + '=' + it.value().toString();
    message_.clear();
    run(Write, args);
}

void SplashSettings::restart(const QString &target) {
    if (busy() || !canRestart(target)) return;
    message_.clear();
    run(Restart, {"--disable-internal-agent", reboot, "restart-target", target});
}

void SplashSettings::finish(bool success) {
    const auto output = process_.output();
    success = success && process_.complete();
    if (operation_ == Read || operation_ == Verify) {
        const auto values = success ? parse(output) : QVariantMap{};
        ready_ = !values.isEmpty();
        if (ready_) {
            preferences_ = values;
            emit loaded();
        }
        if (operation_ == Verify)
            message_ = values == requested_ ? QStringLiteral("saved")
                                            : QStringLiteral("verify");
        else {
            if (!ready_) message_ = QStringLiteral("unavailable");
            return run(Result, {"result"});
        }
    } else if (operation_ == Result) {
        if (success && output.size() <= 2048) result_ = QString::fromUtf8(output).trimmed();
    } else if (operation_ == Write && success) {
        return run(Verify, {"show"});
    } else {
        message_ = success ? QStringLiteral("restart")
                           : QStringLiteral("refused");
    }
    operation_ = Idle;
    emit changed();
}
}
