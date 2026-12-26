// SPDX-License-Identifier: MIT
#pragma once
#include <QFileSystemWatcher>
#include <QJsonDocument>
#include <QJsonObject>
#include <QProcess>
#include <QTimer>

// Initial and event-driven reads must never pin the Plasma popup. Only a
// user action (including a queued action) can keep it open for authorization.
class UsbSessionModel final : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantMap state READ state NOTIFY stateChanged)
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)
    Q_PROPERTY(QString error READ error NOTIFY errorChanged)
public:
    explicit UsbSessionModel(QObject *parent = nullptr) : QObject(parent) {
        settle_.setSingleShot(true);
        settle_.setInterval(100);
        connect(&settle_, &QTimer::timeout, this, &UsbSessionModel::refresh);
        connect(&watch_, &QFileSystemWatcher::directoryChanged, this, [this] {
            if (!settle_.isActive()) settle_.start();
        });
    }
    QVariantMap state() const { return state_; }
    bool busy() const { return writing_ || !queued_.isEmpty(); }
    QString error() const { return error_; }
    Q_INVOKABLE void refresh() {
        if (job_) { dirty_ = true; return; }
        start({"mode"}, false);
    }
    Q_INVOKABLE void request(const QStringList &args) {
        if (args.isEmpty() || busy()) return;
        if (args == QStringList{"mode"}) { refresh(); return; }
        if (job_) queued_ = args;
        else start(args, true);
        emit busyChanged();
    }
signals:
    void stateChanged();
    void busyChanged();
    void errorChanged();
private:
    void start(const QStringList &args, bool write) {
        writing_ = write;
        if (watch_.directories().isEmpty()) watch_.addPath("/run/uke-usb-events");
        auto *job = job_ = new QProcess(this);
        job->setStandardInputFile(QProcess::nullDevice());
        auto finish = [this, job](bool ok) {
            if (job_ != job) return;
            job_ = nullptr;
            job->deleteLater();
            if (!queued_.isEmpty()) {
                // Discard the stale read. The command returns the full state.
                auto next = queued_;
                queued_.clear();
                start(next, true);
                return;
            }
            const auto result = QJsonDocument::fromJson(job->readAllStandardOutput()).object();
            QVariantMap nextState;
            QString nextError;
            if (ok && result["mode"].isString()) nextState = result.toVariantMap();
            else {
                nextError = QString::fromUtf8(job->readAllStandardError().left(300)).trimmed();
                if (nextError.isEmpty()) nextError = QStringLiteral("USB service unavailable");
            }
            const bool wasWriting = writing_;
            const bool stateDiff = state_ != nextState;
            const bool errorDiff = error_ != nextError;
            state_ = nextState;
            error_ = nextError;
            writing_ = false;
            if (dirty_ && !settle_.isActive()) settle_.start();
            dirty_ = false;
            if (stateDiff) emit stateChanged();
            if (errorDiff) emit errorChanged();
            if (wasWriting) emit busyChanged();
        };
        connect(job, &QProcess::finished, this, [finish](int code, QProcess::ExitStatus status) {
            finish(code == 0 && status == QProcess::NormalExit);
        });
        connect(job, &QProcess::errorOccurred, this, [finish](auto error) {
            if (error == QProcess::FailedToStart) finish(false);
        });
        QTimer::singleShot(120000, job, &QProcess::kill);
        job->start("/usr/bin/ukectl", QStringList{"usb"} + args + QStringList{"--json"});
    }
    QProcess *job_ = nullptr;
    QFileSystemWatcher watch_;
    QTimer settle_;
    QVariantMap state_;
    QString error_;
    QStringList queued_;
    bool writing_ = false, dirty_ = false;
};
