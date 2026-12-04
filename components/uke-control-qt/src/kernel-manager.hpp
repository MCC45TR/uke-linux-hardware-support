// SPDX-License-Identifier: MIT
#pragma once
#include "model-data.hpp"
#include <QFutureWatcher>
#include <QSocketNotifier>
#include <functional>
namespace uq {
class KernelManager : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantList devices READ devices NOTIFY devicesChanged)
    Q_PROPERTY(QVariantList sensors READ sensors NOTIFY devicesChanged)
    Q_PROPERTY(QVariantMap state READ state NOTIFY changed)
    Q_PROPERTY(QVariantMap review READ review NOTIFY reviewChanged)
    Q_PROPERTY(bool active READ active NOTIFY changed)
    Q_PROPERTY(bool busy READ busy NOTIFY changed)
    Q_PROPERTY(int revision READ revision NOTIFY changed)
    Q_PROPERTY(QString message READ message NOTIFY changed)
    Q_PROPERTY(int interval READ interval NOTIFY changed)
    Fixture fixture_;
    bool restricted_;
    std::function<QJsonObject()> reader_;
    QString message_,outcome_;
    int revision_=0;
    QTimer timer_,deadline_;
    QFutureWatcher<QJsonObject> worker_;
    std::unique_ptr<UkeQtMonitorRead, decltype(&uke_qt_monitor_read_drop)> monitorRead_{
        nullptr, uke_qt_monitor_read_drop};
    std::unique_ptr<QSocketNotifier> monitorReadNotifier_;
    std::unique_ptr<Query> sensorQuery_;
    std::unique_ptr<UkeQtKernelSetting, decltype(&uke_qt_kernel_setting_drop)> write_{nullptr, uke_qt_kernel_setting_drop};
    std::unique_ptr<QSocketNotifier> writeNotifier_;
    std::unique_ptr<UkeQtMonitor, decltype(&uke_qt_monitor_drop)> monitor_{uke_qt_monitor_new(), uke_qt_monitor_drop};
    QVariantList devices_,sensors_;
    QString selectedSensor_;
    std::uint64_t sensorSelectionRevision_ = 0;
    QVariantMap state_,review_;
    std::unique_ptr<UkeQtTimeline, decltype(&uke_qt_timeline_drop)> history_{
        uke_qt_timeline_new(), uke_qt_timeline_drop};
    UkeQtMonitorSessionState session() const { return uke_qt_monitor_session_state(monitor_.get()); }
    void pauseDelivery();
    void startMonitorRead();
    void stopMonitorRead();
    void finishMonitorRead(const QByteArray &snapshot);
    void accept(const QByteArray &snapshot);
    void startSensorRead();
    void acceptSensors(const QByteArray &snapshot, bool inventory = true);
    void failSensorRead(const QString &message);
    void failure(const QString &message);
    void finishWrite(UkeQtKernelSettingOutcome outcome, const QString &error, unsigned generation);
    QString sessionReport(bool includeSamples) const;
public:
    explicit KernelManager(Fixture fixture,QObject *parent=nullptr,bool restricted=false,std::function<QJsonObject()> reader={});
    ~KernelManager() override;
    QVariantList devices()const{return devices_;}
    QVariantList sensors()const{return sensors_;}
    QVariantMap state()const{return state_;}
    QVariantMap review()const{return review_;}
    bool active()const{return session().active;}
    bool busy()const{return session().reading||sensorQuery_||write_;}
    int revision()const{return revision_;}
    QString message()const{return outcome_.isEmpty()?message_:outcome_;}
    int interval()const{return session().interval_seconds;}
    void open(const QString &mode);
    void close();
    Q_INVOKABLE void start();
    Q_INVOKABLE void pause();
    Q_INVOKABLE void refresh();
    Q_INVOKABLE void setInterval(int seconds);
    Q_INVOKABLE void selectSensor(const QString &id);
    Q_INVOKABLE QVariantMap plot(const QString &metric,int seconds=120,double maximum=0)const;
    Q_INVOKABLE QVariantList choices(const QString &id,const QString &field)const;
    Q_INVOKABLE QString current(const QString &id,const QString &field)const;
    Q_INVOKABLE QString format(const QVariant &value,const QString &unit={})const;
    Q_INVOKABLE bool prepare(const QString &id,const QString &field,const QString &value);
    Q_INVOKABLE bool prepareResource(const QString &id,const QString &value);
    Q_INVOKABLE bool prepareApplication(const QString &unit,const QString &preset);
    Q_INVOKABLE QString summary()const;
    Q_INVOKABLE bool exportReport(const QUrl &url);
    Q_INVOKABLE void dismissReview();
    Q_INVOKABLE bool apply(const QString &token);
signals:
    void changed();
    void devicesChanged();
    void reviewChanged();
};
}
