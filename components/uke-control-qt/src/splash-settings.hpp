// SPDX-License-Identifier: MIT
#pragma once
#include "helper-process.hpp"
#include <QVariantMap>

namespace uq {
class SplashSettings final : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantMap preferences READ preferences NOTIFY loaded)
    Q_PROPERTY(QString result READ result NOTIFY changed)
    Q_PROPERTY(QString message READ message NOTIFY changed)
    Q_PROPERTY(bool busy READ busy NOTIFY changed)
    Q_PROPERTY(bool writable READ writable NOTIFY changed)
public:
    SplashSettings(bool simulation, bool restricted);
    QVariantMap preferences() const { return preferences_; }
    QString result() const { return result_; }
    QString message() const { return message_; }
    bool busy() const { return operation_ != Idle; }
    bool writable() const { return !restricted_ && ready_; }
    Q_INVOKABLE bool canRestart(const QString &target) const;
    Q_INVOKABLE void refresh();
    Q_INVOKABLE void apply(const QVariantMap &draft);
    Q_INVOKABLE void restart(const QString &target);
    static QVariantMap parse(const QByteArray &bytes);
signals:
    void changed();
    void loaded();
private:
    enum Operation { Idle, Read, Result, Write, Verify, Restart };
    void run(Operation op, const QStringList &arguments);
    void finish(bool success);
    bool simulation_, restricted_, ready_ = false;
    Operation operation_ = Idle;
    HelperProcess process_;
    QVariantMap preferences_, requested_;
    QString result_, message_;
};
}
