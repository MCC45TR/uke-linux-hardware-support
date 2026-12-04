// SPDX-License-Identifier: MIT
#pragma once
#include <QFutureWatcher>
#include <QObject>
#include <QProcess>
#include <QTimer>
#include <QVariantMap>

namespace uq {
class AudioOutputs : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantMap state READ state NOTIFY changed)
public:
    AudioOutputs(bool restricted, bool simulated);
    QVariantMap state() const { return state_; }
    Q_INVOKABLE void setActive(bool active);
    Q_INVOKABLE void setInputMode(bool input);
    Q_INVOKABLE void refresh();
    Q_INVOKABLE void choose(const QString &sink, uint index);

signals:
    void changed();

private:
    void request(const QString &sink = {}, uint index = 0);
    void subscribe();

    bool restricted_;
    bool simulated_;
    bool active_ = false;
    bool dirty_ = false;
    bool inFlight_ = false;
    bool input_ = false;
    bool requestedInput_ = false;
    bool restartingSubscription_ = false;
    QVariantMap state_;
    QProcess events_;
    QTimer debounce_;
    QFutureWatcher<QVariantMap> request_;
};
}
