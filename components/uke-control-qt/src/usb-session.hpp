// SPDX-License-Identifier: MIT
#pragma once
#include <QFileSystemWatcher>
#include <QJsonDocument>
#include <QJsonObject>
#include <QProcess>
#include <QTimer>

// The same asynchronous model is used by the settings page and the plasmoid.
// The system service publishes only a change notification, never a credential.
class UsbSessionModel final : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantMap state READ state NOTIFY changed)
    Q_PROPERTY(bool busy READ busy NOTIFY changed)
    Q_PROPERTY(QString error READ error NOTIFY changed)
public:
    explicit UsbSessionModel(QObject *parent = nullptr) : QObject(parent) {
        connect(&watch_, &QFileSystemWatcher::directoryChanged, this, [this] {
            if (busy()) dirty_ = true;
            else refresh();
        });
    }
    QVariantMap state() const { return state_; }
    bool busy() const { return job_ != nullptr; }
    QString error() const { return error_; }
    Q_INVOKABLE void refresh() { request({"mode"}); }
    Q_INVOKABLE void request(const QStringList &args) {
        if (busy() || args.isEmpty()) return;
        if (watch_.directories().isEmpty()) watch_.addPath("/run/uke-usb-events");
        auto *job = job_ = new QProcess(this);
        job->setStandardInputFile(QProcess::nullDevice());
        error_.clear();
        emit changed();
        auto finish = [this, job](bool ok) {
            if (job_ != job) return;
            const auto result = QJsonDocument::fromJson(job->readAllStandardOutput()).object();
            if (ok && result["mode"].isString()) state_ = result.toVariantMap();
            else {
                error_ = QString::fromUtf8(job->readAllStandardError().left(300)).trimmed();
                if (error_.isEmpty()) error_ = QStringLiteral("USB service unavailable");
                state_.clear();
            }
            job_ = nullptr;
            job->deleteLater();
            emit changed();
            if (dirty_ && ok) QTimer::singleShot(0, this, &UsbSessionModel::refresh);
            dirty_ = false;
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
signals:
    void changed();
private:
    QProcess *job_ = nullptr;
    QFileSystemWatcher watch_;
    QVariantMap state_;
    QString error_;
    bool dirty_ = false;
};
