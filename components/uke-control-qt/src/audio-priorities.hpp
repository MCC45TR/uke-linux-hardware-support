// SPDX-License-Identifier: MIT
#pragma once
#include <QFutureWatcher>
#include <QObject>
#include <QStringList>
#include <QVariantMap>

namespace uq {
class AudioPriorities : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantMap state READ state NOTIFY changed)
public:
    AudioPriorities(bool restricted, bool simulated);
    QVariantMap state() const { return state_; }
    Q_INVOKABLE void reload();
    Q_INVOKABLE void save(const QStringList &playback, const QStringList &capture,
                          int playbackDelay, int captureDelay, bool waitForIdle, const QString &revision);

signals:
    void changed();

private:
    void start(QFuture<QVariantMap> job);
    bool restricted_;
    bool simulated_;
    QVariantMap state_;
    QFutureWatcher<QVariantMap> task_;
};
} // namespace uq
