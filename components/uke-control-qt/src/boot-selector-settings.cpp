// SPDX-License-Identifier: MIT
#include "boot-selector-settings.hpp"

#include <QFile>
#include <QRegularExpression>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

namespace uq {
namespace {
constexpr auto statusPath = "/run/uke-boot-selector/status";
constexpr auto bootIdPath = "/proc/sys/kernel/random/boot_id";
constexpr auto settingsHelper = "/usr/libexec/uke-control-qt/boot-selector-settings";

bool systemName(const QByteArray &value) {
    return value == "fedora" || value == "android";
}

QByteArray readStatusFile() {
    const int fd = open(statusPath, O_RDONLY | O_NONBLOCK | O_CLOEXEC | O_NOFOLLOW);
    if (fd < 0) return {};
    struct stat info{};
    QFile file;
    if (fstat(fd, &info) < 0 || !S_ISREG(info.st_mode) || info.st_uid != 0 ||
        (info.st_mode & 0022) || info.st_nlink != 1 || info.st_size > 512 ||
        !file.open(fd, QIODevice::ReadOnly, QFileDevice::AutoCloseHandle)) {
        close(fd);
        return {};
    }
    return file.read(513);
}
} // namespace

QVariantMap parseBootSelectorStatus(const QByteArray &status, const QByteArray &bootId) {
    if (status.size() > 512) return {};
    const auto fields = status.split('\n');
    if (fields.size() != 10 || fields[0] != "uke-boot-selector-v1" || !fields[9].isEmpty() ||
        fields[2] != bootId || (fields[3] != "menu" && fields[3] != "cover") ||
        !systemName(fields[4]) || (fields[6] != "0" && fields[6] != "1") || !systemName(fields[7]))
        return {};
    static const QRegularExpression uuid(QStringLiteral("^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$"));
    if (!uuid.match(QString::fromLatin1(fields[1])).hasMatch() ||
        !uuid.match(QString::fromLatin1(fields[2])).hasMatch()) return {};
    bool timeoutOk = false;
    const auto timeout = fields[5].toInt(&timeoutOk);
    bool generationOk = false;
    const auto generation = fields[8].toULongLong(&generationOk);
    if (!timeoutOk || timeout < 0 || timeout > 60 || fields[5] != QByteArray::number(timeout) ||
        !generationOk || generation == 0 || fields[8] != QByteArray::number(generation)) return {};
    return {{QStringLiteral("mode"), QString::fromLatin1(fields[3])},
            {QStringLiteral("preferred"), QString::fromLatin1(fields[4])},
            {QStringLiteral("timeout"), timeout}, {QStringLiteral("remember"), fields[6] == "1"},
            {QStringLiteral("closed"), QString::fromLatin1(fields[7])},
            {QStringLiteral("generation"), QString::fromLatin1(fields[8])}};
}

BootSelectorSettings::BootSelectorSettings(bool simulation, bool readOnly)
    : simulation_(simulation), readOnly_(readOnly) {
    job_.setStandardOutputFile(QProcess::nullDevice());
    job_.setStandardErrorFile(QProcess::nullDevice());
    connect(&job_, &QProcess::stateChanged, this, &BootSelectorSettings::changed);
    connect(&job_, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
        if (error != QProcess::FailedToStart) return;
        message_ = tr("Could not start boot settings authorization.");
        requested_.clear();
        emit changed();
    });
    connect(&job_, &QProcess::finished, this, [this](int exitCode, QProcess::ExitStatus status) {
        readStatus();
        auto observed = preferences_;
        observed.remove(QStringLiteral("generation"));
        message_ = exitCode == 0 && status == QProcess::NormalExit && observed == requested_
            ? tr("Boot settings saved.")
            : tr("Boot settings were not verified. Review the current values and try again.");
        requested_.clear();
        emit changed();
    });
}

void BootSelectorSettings::readStatus() {
    preferences_.clear();
    if (simulation_) return;
    QFile boot(bootIdPath);
    if (boot.open(QIODevice::ReadOnly)) preferences_ = parseBootSelectorStatus(readStatusFile(), boot.read(64).trimmed());
}

void BootSelectorSettings::refresh() {
    if (busy()) return;
    message_.clear();
    readStatus();
    emit changed();
}

void BootSelectorSettings::apply(const QString &mode, const QString &preferred, int timeout,
                                 bool remember, const QString &closed) {
    if (readOnly_ || simulation_ || busy() || preferences_.isEmpty() ||
        (mode != QStringLiteral("menu") && mode != QStringLiteral("cover")) ||
        !systemName(preferred.toLatin1()) || !systemName(closed.toLatin1()) || timeout < 0 || timeout > 60) return;
    requested_ = {{QStringLiteral("mode"), mode}, {QStringLiteral("preferred"), preferred},
                  {QStringLiteral("timeout"), timeout}, {QStringLiteral("remember"), remember},
                  {QStringLiteral("closed"), closed}};
    message_.clear();
    job_.start(QStringLiteral("/usr/bin/pkexec"), {QString::fromLatin1(settingsHelper),
        preferences_.value(QStringLiteral("generation")).toString(), mode, preferred, QString::number(timeout),
        remember ? QStringLiteral("1") : QStringLiteral("0"), closed});
}
} // namespace uq
