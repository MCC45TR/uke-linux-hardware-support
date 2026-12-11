// SPDX-License-Identifier: MIT
#pragma once
#include <QObject>
#include <QProcess>
#include <QStringList>
#include <QTimer>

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

public:
    explicit PressureTask(QObject *parent = nullptr);
    ~PressureTask() override;
    bool available() const;
    bool ioBudgetAvailable() const;
    bool busy() const { return busy_; }
    bool stopping() const { return stopping_; }
    QString status() const { return status_; }
    QString details() const { return QString::fromUtf8(output_); }
    void start(const QString &program, const QString &argumentLines, const QString &directory,
               const QString &foregroundPid, bool cpuPressure);
    void startIoBudget(const QString &program, const QString &argumentLines, const QString &directory,
                       const QString &budgetDirectory, int level);
    Q_INVOKABLE void cancel();

signals:
    void changed();

private:
    bool validateCommand(const QString &program, const QString &argumentLines, const QString &directory);
    void launch(const QString &launcher, QStringList arguments, const QString &program,
                const QString &argumentLines, const QString &directory);
    void readOutput();
    void signalGroup(int signal);
    void finish(const QString &status);

    QProcess job_;
    QTimer stopTimer_;
    bool busy_ = false;
    bool stopping_ = false;
    QString status_;
    QByteArray output_;
};
} // namespace uq
