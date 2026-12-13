// SPDX-License-Identifier: MIT
#pragma once

#include <QByteArray>
#include <QObject>
#include <QProcess>
#include <QVariantMap>

namespace uq {
QVariantMap parseBootSelectorStatus(const QByteArray &status, const QByteArray &bootId);

class BootSelectorSettings final : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantMap preferences READ preferences NOTIFY changed)
    Q_PROPERTY(bool busy READ busy NOTIFY changed)
    Q_PROPERTY(QString message READ message NOTIFY changed)

public:
    BootSelectorSettings(bool simulation, bool readOnly);
    QVariantMap preferences() const { return preferences_; }
    bool busy() const { return job_.state() != QProcess::NotRunning; }
    QString message() const { return message_; }
    Q_INVOKABLE void refresh();
    Q_INVOKABLE void apply(const QString &mode, const QString &preferred, int timeout,
                           bool remember, const QString &closed);

signals:
    void changed();

private:
    void readStatus();
    bool simulation_;
    bool readOnly_;
    QVariantMap preferences_;
    QVariantMap requested_;
    QString message_;
    QProcess job_;
};
} // namespace uq
