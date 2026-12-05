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
    enum Mode { Outputs, Inputs, Playback, Recording };
    AudioOutputs(bool restricted, bool simulated);
    QVariantMap state() const { return state_; }
    Q_INVOKABLE void setActive(bool active);
    Q_INVOKABLE void setMode(int mode);
    Q_INVOKABLE void refresh();
    Q_INVOKABLE void choose(const QString &sink, uint index);
    Q_INVOKABLE void moveStream(uint stream, const QString &serial, const QString &device, uint index);

signals:
    void changed();

private:
    void request(const QString &sink = {}, uint index = 0, uint stream = 0, const QString &serial = {});
    void subscribe();

    bool restricted_;
    bool simulated_;
    bool active_ = false;
    bool dirty_ = false;
    bool inFlight_ = false;
    Mode mode_ = Outputs;
    Mode requestedMode_ = Outputs;
    bool restartingSubscription_ = false;
    QVariantMap state_;
    QProcess events_;
    QTimer debounce_;
    QFutureWatcher<QVariantMap> request_;
};
}
