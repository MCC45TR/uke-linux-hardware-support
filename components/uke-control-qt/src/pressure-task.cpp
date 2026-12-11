// SPDX-License-Identifier: MIT
#include "pressure-task.hpp"
#include <KLocalizedString>
#include <QDir>
#include <QFileInfo>
#include <QRegularExpression>
#include <csignal>
#include <sys/types.h>
#include <unistd.h>

namespace uq {
namespace {
const auto launcher = QStringLiteral("/usr/bin/uke-psi-background");

bool validPath(const QString &path) {
    return QDir::isAbsolutePath(path) && path.toUtf8().size() < 4096 &&
        !path.contains(QChar::Null);
}
} // namespace

PressureTask::PressureTask(QObject *parent) : QObject(parent) {
    QProcess::UnixProcessParameters parameters;
    parameters.flags = QProcess::UnixProcessFlag::CreateNewSession;
    job_.setUnixProcessParameters(parameters);
    job_.setStandardInputFile(QProcess::nullDevice());
    job_.setProcessChannelMode(QProcess::MergedChannels);
    stopTimer_.setSingleShot(true);
    stopTimer_.setInterval(5000);
    connect(&stopTimer_, &QTimer::timeout, this, [this] { signalGroup(SIGKILL); });
    connect(&job_, &QProcess::readyReadStandardOutput, this, &PressureTask::readOutput);
    connect(&job_, &QProcess::started, this, [this] {
        if (stopping_) {
            signalGroup(SIGTERM);
            stopTimer_.start();
        } else {
            status_ = i18n("Background command is running.");
            emit changed();
        }
    });
    connect(&job_, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart)
            finish(i18n("The pressure monitor could not start."));
    });
    connect(&job_, &QProcess::finished, this, [this](int code, QProcess::ExitStatus exit) {
        readOutput();
        if (exit == QProcess::NormalExit && code == 0)
            finish(i18n("Background command finished."));
        else if (stopping_ && (exit == QProcess::CrashExit || code == 128 + SIGTERM || code == 128 + SIGKILL))
            finish(i18n("Background command stopped."));
        else if (exit == QProcess::CrashExit)
            finish(i18n("The pressure monitor terminated unexpectedly."));
        else
            finish(i18n("Background command exited with code %1.", code));
    });
}

PressureTask::~PressureTask() {
    stopTimer_.stop();
    disconnect(&job_, nullptr, this, nullptr);
    if (job_.state() == QProcess::Starting) job_.waitForStarted(1000);
    if (job_.state() == QProcess::Running) {
        signalGroup(SIGTERM);
        if (!job_.waitForFinished(1000)) {
            signalGroup(SIGKILL);
            job_.waitForFinished(1000);
        }
    }
}

bool PressureTask::available() const { return QFileInfo(launcher).isExecutable(); }

void PressureTask::start(const QString &program, const QString &argumentLines, const QString &directory,
                         const QString &foregroundPid, bool cpuPressure) {
    if (busy_) return;
    output_.clear();
    if (!available()) {
        finish(i18n("Install Uke Control’s pressure monitor to run a background command."));
        return;
    }
    const QFileInfo executable(program);
    if (!validPath(program) || !executable.isFile() || !executable.isExecutable()) {
        finish(i18n("Choose an executable local file."));
        return;
    }
    if (!directory.isEmpty() && (!validPath(directory) || !QFileInfo(directory).isDir())) {
        finish(i18n("Choose an existing local working directory."));
        return;
    }

    bool validPid = false;
    const auto pid = foregroundPid.toInt(&validPid);
    static const QRegularExpression digits(QRegularExpression::anchoredPattern(QStringLiteral("[0-9]{1,10}")));
    if ((cpuPressure || !foregroundPid.isEmpty()) &&
        (!validPid || pid <= 0 || !digits.match(foregroundPid).hasMatch())) {
        finish(i18n("Enter a positive process ID to monitor a foreground application."));
        return;
    }
    if (argumentLines.toUtf8().size() > 32768 || argumentLines.contains(QChar::Null)) {
        finish(i18n("Enter one argument per line, up to 32 KiB in total."));
        return;
    }
    QStringList arguments;
    if (validPid) arguments << QStringLiteral("--foreground-pid") << QString::number(pid);
    if (cpuPressure) arguments << QStringLiteral("--cpu-pressure");
    arguments << QStringLiteral("--") << program;
    if (!argumentLines.isEmpty()) {
        auto provided = argumentLines.split('\n');
        if (argumentLines.endsWith('\n')) provided.removeLast();
        arguments += provided;
    }

    job_.setWorkingDirectory(directory.isEmpty() ? QDir::homePath() : directory);
    busy_ = true;
    status_ = i18n("Starting background command…");
    job_.start(launcher, arguments);
    emit changed();
}

void PressureTask::cancel() {
    if (!busy_ || stopping_) return;
    stopping_ = true;
    status_ = i18n("Stopping background command…");
    if (job_.state() == QProcess::Running) {
        signalGroup(SIGTERM);
        stopTimer_.start();
    }
    emit changed();
}

void PressureTask::signalGroup(int signal) {
    const auto pid = static_cast<pid_t>(job_.processId());
    if (job_.state() == QProcess::Running && pid > 1)
        ::kill(-pid, signal);
}

void PressureTask::readOutput() {
    constexpr qsizetype limit = 8192;
    const auto tail = job_.readAllStandardOutput().right(limit);
    if (tail.isEmpty()) return;
    output_ = (output_ + tail).right(limit);
    emit changed();
}

void PressureTask::finish(const QString &status) {
    stopTimer_.stop();
    busy_ = stopping_ = false;
    status_ = status;
    emit changed();
}
} // namespace uq
