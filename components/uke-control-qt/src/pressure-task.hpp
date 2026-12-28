// SPDX-License-Identifier: MIT
#pragma once
#include "process-group.hpp"
#include <QFile>
#include <QObject>
#include <QProcess>
#include <QStringList>
#include <QTimer>
#include <memory>

namespace uq {
QStringList storageIoLimits(int level);

class PressureTask : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool available READ available CONSTANT)
    Q_PROPERTY(bool ioBudgetAvailable READ ioBudgetAvailable CONSTANT)
    Q_PROPERTY(bool busy READ busy NOTIFY changed)
    Q_PROPERTY(bool stopping READ stopping NOTIFY changed)
    Q_PROPERTY(QString status READ status NOTIFY changed)
    Q_PROPERTY(QString details READ details NOTIFY changed)
    Q_PROPERTY(bool windowPickingAvailable READ windowPickingAvailable CONSTANT)
    Q_PROPERTY(bool pickingWindow READ pickingWindow NOTIFY windowSelectionChanged)
    Q_PROPERTY(QString windowSelectionStatus READ windowSelectionStatus NOTIFY windowSelectionChanged)

public:
    explicit PressureTask(QObject *parent = nullptr);
    ~PressureTask() override;
    bool available() const;
    bool ioBudgetAvailable() const;
    bool busy() const { return busy_; }
    bool stopping() const { return stopping_; }
    QString status() const { return status_; }
    QString details() const { return QString::fromUtf8(output_); }
    bool windowPickingAvailable() const;
    bool pickingWindow() const { return pickingWindow_; }
    QString windowSelectionStatus() const { return windowSelectionStatus_; }
    void pickForegroundWindow();
    Q_INVOKABLE void forgetForegroundWindowUnless(const QString &pid);
    void start(const QString &program, const QString &argumentLines, const QString &directory,
               const QString &foregroundPid, bool cpuPressure);
    void startIoBudget(const QString &program, const QString &argumentLines, const QString &directory,
                       const QString &budgetDirectory, int level);
    Q_INVOKABLE void cancel();

signals:
    void changed();
    void windowSelectionChanged();
    void foregroundWindowPicked(const QString &pid);

private:
    bool validateCommand(const QString &program, const QString &argumentLines, const QString &directory);
    void launch(const QString &launcher, QStringList arguments, const QString &program,
                const QString &argumentLines, const QString &directory);
    void readOutput();
    void finish(const QString &status);

    QProcess job_;
    ProcessGroup group_;
    QTimer stopTimer_;
    bool busy_ = false;
    bool stopping_ = false;
    bool pickingWindow_ = false;
    QString status_;
    QByteArray output_;
    QString windowSelectionStatus_;
    QString selectedPid_;
    std::unique_ptr<QFile> selectedProcess_;
};
} // namespace uq
