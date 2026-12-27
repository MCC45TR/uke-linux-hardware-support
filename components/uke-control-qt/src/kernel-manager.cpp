// SPDX-License-Identifier: MIT
#include "kernel-manager.hpp"
#include "frequency-source.hpp"
#include "resource-source.hpp"
#include <QtConcurrent>
#include <KLocalizedString>
#include <QGuiApplication>
#include <QSaveFile>
#include <cmath>
namespace uq {
namespace {
QString reason(const QString &error) {
    const QMap<QString,QString> reasons{{"settings_changed",i18n("Settings changed elsewhere. Refresh and review the request again.")},
      {"minimum_exceeds_maximum",i18n("The minimum frequency must not exceed the maximum.")},
      {"frequency_not_advertised",i18n("Choose a frequency advertised by this driver.")},
      {"governor_not_supported",i18n("Choose a supported automatic governor.")},
      {"outside_hardware_limits",i18n("The requested frequency is outside the hardware limits.")},
      {"readback_differs",i18n("The driver returned a different value. The kernel may have limited the request; refresh to inspect it.")},
      {"write_failed",i18n("The driver refused the change. Current settings remain visible.")}};
    return reasons.value(error,i18n("This provider cannot accept that request. Refresh its current state."));
}

QJsonArray localizedEvents(const QJsonArray &entries) {
    QJsonArray events;
    for (const auto &entry : entries) {
        const auto event = entry.toObject();
        const auto kind = event.value("kind").toString();
        const auto title = kind == "power" ? i18n("System power profile") : event.value("title").toString();
        auto value = event.value("value").toString();
        if (kind == "pressure")
            value = value == "elevated" ? i18n("Elevated pressure") : i18n("Below 10% pressure");
        const auto time = QDateTime::fromMSecsSinceEpoch(event.value("at").toInteger()).time();
        events.append(QJsonObject{{"time", time.toString("HH:mm:ss")}, {"title", title}, {"value", value}});
    }
    return events;
}
}
KernelManager::KernelManager(Fixture f,QObject *parent,bool restricted,std::function<QJsonObject()> reader):QObject(parent),fixture_(std::move(f)),restricted_(restricted),reader_(std::move(reader)) {
    deadline_.setSingleShot(true);
    connect(&timer_, &QTimer::timeout, this, [this] {
        if (QString::fromLatin1(session().page) != "sensors" || !selectedSensor_.isEmpty())
            refresh();
    });
    connect(&deadline_,&QTimer::timeout,this,[this]{pause();message_=i18n("Monitoring paused after ten minutes. Start again to continue.");emit changed();});
    connect(&worker_, &QFutureWatcher<QJsonObject>::finished, this, [this] {
        finishMonitorRead(QJsonDocument(worker_.result()).toJson(QJsonDocument::Compact));
    });
    connect(qGuiApp,&QGuiApplication::applicationStateChanged,this,[this](Qt::ApplicationState state){if(state!=Qt::ApplicationActive&&active()){pause();message_=i18n("Monitoring paused while the application is inactive.");emit changed();}});
}
KernelManager::~KernelManager(){pause();}
void KernelManager::open(const QString &mode) {
    const auto encoded = mode.toUtf8();
    if (encoded.contains('\0')) return;
    const auto change = uke_qt_monitor_session_open(monitor_.get(), encoded.constData());
    if (change == UkeQtMonitorPageUnsupported) return;
    if (change == UkeQtMonitorPageChanged) {
        pauseDelivery();
        dismissReview();
        outcome_.clear();
        message_.clear();
        const std::uint8_t noSensor = 0;
        uke_qt_monitor_select_sensor(monitor_.get(), history_.get(), &noSensor, 0);
        selectedSensor_.clear();
        uke_qt_timeline_clear(history_.get());
        state_ = {};
        devices_.clear();
        sensors_.clear();
        emit devicesChanged();
    }
    refresh();
}
void KernelManager::start() {
    const auto schedule = uke_qt_monitor_session_start(monitor_.get(), bool(write_));
    if (!schedule.interval_ms) return;
    timer_.start(schedule.interval_ms);
    deadline_.start(schedule.limit_ms);
    refresh();
    emit changed();
}

void KernelManager::pauseDelivery() {
    uke_qt_monitor_reset(monitor_.get());
    timer_.stop();
    deadline_.stop();
    sensorQuery_.reset();
    if (!session().reading)
        stopMonitorRead();
    uke_qt_timeline_gap(history_.get());
    emit changed();
}

void KernelManager::pause() {
    uke_qt_monitor_session_pause(monitor_.get());
    pauseDelivery();
}

void KernelManager::close() {
    pause();
    const bool removed = bool(monitorRead_);
    stopMonitorRead();
    uke_qt_monitor_session_close(monitor_.get(), removed);
    dismissReview();
    emit changed();
}

void KernelManager::setInterval(int seconds) {
    if (!uke_qt_monitor_session_interval(monitor_.get(), seconds)) return;
    if (active()) timer_.start(seconds * 1000);
    emit changed();
}

void KernelManager::refresh() {
    const auto task = uke_qt_monitor_session_sample(monitor_.get(), fixture_.enabled, sensorQuery_ || write_);
    switch (task) {
    case UkeQtMonitorTaskIdle:
        return;
    case UkeQtMonitorTaskSimulatedSensors:
    case UkeQtMonitorTaskSimulatedSystem: {
        const bool sensors = task == UkeQtMonitorTaskSimulatedSensors;
        const auto data = fixture_.results.value(sensors ? "sensors.once" : "manager.sample")
            .toObject().value("data").toObject();
        const auto snapshot = QJsonDocument(data).toJson(QJsonDocument::Compact);
        if (sensors) acceptSensors(snapshot);
        else accept(snapshot);
        return;
    }
    case UkeQtMonitorTaskSensors:
        startSensorRead();
        return;
    case UkeQtMonitorTaskSystem:
        if (reader_)
            worker_.setFuture(QtConcurrent::run(reader_));
        else
            startMonitorRead();
        emit changed();
        return;
    }
}

void KernelManager::startMonitorRead() {
    if (!monitorRead_) {
        monitorRead_.reset(uke_qt_monitor_read_open());
        if (!monitorRead_) {
            finishMonitorRead({});
            return;
        }
        monitorReadNotifier_ = std::make_unique<QSocketNotifier>(
            uke_qt_monitor_read_fd(monitorRead_.get()), QSocketNotifier::Read, this);
        connect(monitorReadNotifier_.get(), &QSocketNotifier::activated, this, [this] {
            const auto sample = uke_qt_monitor_read_take(monitorRead_.get());
            if (sample.ready) {
                const std::unique_ptr<char, decltype(&uke_qt_text_drop)> document(sample.document, uke_qt_text_drop);
                finishMonitorRead(document ? QByteArray(document.get()) : QByteArray{});
            }
        });
    }
    if (!uke_qt_monitor_read_request(monitorRead_.get(), session().page)) {
        stopMonitorRead();
        finishMonitorRead({});
    }
}

void KernelManager::stopMonitorRead() {
    if (auto *notifier = monitorReadNotifier_.release()) {
        notifier->setEnabled(false);
        notifier->disconnect(this);
        notifier->deleteLater();
    }
    monitorRead_.reset();
}

void KernelManager::finishMonitorRead(const QByteArray &snapshot) {
    const auto completion = uke_qt_monitor_session_finish(monitor_.get());
    if (completion.close_reader)
        stopMonitorRead();
    if (completion.accept)
        accept(snapshot);
    if (session().follow_up)
        QTimer::singleShot(0, this, &KernelManager::refresh);
    emit changed();
}
void KernelManager::failure(const QString &message){message_=message;uke_qt_timeline_gap(history_.get());++revision_;emit changed();}
void KernelManager::accept(const QByteArray &snapshot) {
    const std::unique_ptr<char, decltype(&uke_qt_text_drop)> reply(uke_qt_monitor_observe(
        monitor_.get(), history_.get(), reinterpret_cast<const std::uint8_t *>(snapshot.constData()),
        snapshot.size()), uke_qt_text_drop);
    if (!reply) {
        failure(i18n("Monitoring data could not be read. Previous values may be stale."));
        return;
    }
    const auto normalized = QJsonDocument::fromJson(QByteArray(reply.get())).object();
    const auto state = normalized.value("state").toObject();
    const auto metadata = normalized.value("metadata").toArray().toVariantList();
    state_ = state.toVariantMap();
    state_["sampledAt"] = QDateTime::currentDateTime().toString(Qt::ISODate);
    if (state.contains("events"))
        state_["events"] = localizedEvents(state.value("events").toArray()).toVariantList();
    if(metadata!=devices_){devices_=metadata;emit devicesChanged();}
    const auto page = QString::fromLatin1(session().page);
    message_=metadata.isEmpty()&&(page=="cpu"||page=="gpu")?i18n("No CPU/GPU frequency provider is exported by this kernel."):QString();++revision_;emit changed();
}
void KernelManager::startSensorRead() {
    const auto source = sensors_.isEmpty() ? QString{} : selectedSensor_;
    const bool inventory = source.isEmpty();
    const auto selectionRevision = sensorSelectionRevision_;
    try {
        sensorQuery_ = inventory ? std::make_unique<Query>("sensors.inventory")
                                 : std::make_unique<Query>("sensors.sample", Values{{"source", source.toStdString()}});
    } catch (const std::exception &) {
        failSensorRead(i18n("The sensor provider could not be started."));
        return;
    }
    sensorQuery_->watch(this, [this, inventory, source, selectionRevision](const Result &sample) {
        const auto completedQuery = std::move(sensorQuery_);
        if (!inventory && selectionRevision != sensorSelectionRevision_) {
            refresh();
            emit changed();
            return;
        }
        if (!sample.output_usable) {
            failSensorRead(i18n("The sensor reading failed."));
            return;
        }
        const auto snapshot = QByteArray::fromStdString(sample.output);
        const auto report = QJsonDocument::fromJson(snapshot).object();
        const auto readings = report.value("readings").toArray();
        if (report.value("schema").toString() != "org.uke.control.sensors.v1" ||
                (!inventory && (readings.size() != 1 ||
                 readings.first().toObject().value("source").toString() != source))) {
            failSensorRead(i18n("The sensor provider returned an invalid result."));
            return;
        }
        acceptSensors(snapshot, inventory);
    });
    emit changed();
}

void KernelManager::failSensorRead(const QString &message) {
    auto values = state_.value("sensorValues").toMap();
    if (!selectedSensor_.isEmpty())
        values[selectedSensor_] = QVariantMap{{"status", message}};
    state_["sensorValues"] = values;
    uke_qt_timeline_gap(history_.get());
    failure(message);
}

void KernelManager::acceptSensors(const QByteArray &snapshot, bool inventory) {
    const std::unique_ptr<char, decltype(&uke_qt_text_drop)> reply(uke_qt_monitor_observe_sensors(
        monitor_.get(), history_.get(), reinterpret_cast<const std::uint8_t *>(snapshot.constData()),
        snapshot.size()), uke_qt_text_drop);
    if (!reply) {
        failSensorRead(i18n("The sensor reading failed."));
        return;
    }
    const auto report = QJsonDocument::fromJson(QByteArray(reply.get())).object();
    const QMap<QString, QString> labels{
        {"HasAccelerometer", i18n("Accelerometer available")}, {"AccelerometerOrientation", i18n("Orientation")},
        {"AccelerometerTilt", i18n("Tilt")}, {"HasAmbientLight", i18n("Ambient light available")},
        {"LightLevel", i18n("Ambient light")}, {"HasProximity", i18n("Proximity sensor available")},
        {"ProximityNear", i18n("Object nearby")}, {"HasCompass", i18n("Compass available")},
        {"CompassHeading", i18n("Compass heading")},
    };
    QVariantList catalog = inventory ? QVariantList{} : sensors_;
    for (const auto &entry : report.value("catalog").toArray()) {
        const auto sensor = entry.toObject();
        const auto label = sensor.value("label").toString();
        QVariantMap descriptor{{"id", sensor.value("id").toString()},
            {"title", labels.value(label, safe(label.toStdString()))},
            {"unit", safe(sensor.value("unit").toString().toStdString())}, {"group", sensor.value("group").toString()}};
        if (inventory) {
            catalog << descriptor;
        } else {
            for (auto &item : catalog) {
                if (item.toMap().value("id") == descriptor.value("id")) {
                    item = std::move(descriptor);
                    break;
                }
            }
        }
    }
    const auto readings = report.value("values").toObject();
    QVariantMap values = inventory ? QVariantMap{} : state_.value("sensorValues").toMap();
    for (auto it = readings.begin(); it != readings.end(); ++it) {
        const auto reading = it.value().toObject();
        const auto kind = reading.value("statusKind").toString();
        QString status = kind == "cached" ? i18n("Cached value; sample age unknown")
            : kind == "read" ? i18n("Read from the kernel; sample age unknown")
            : kind == "timeout" ? i18n("The kernel timed out waiting for a sample")
            : kind == "stale" ? i18n("The provider's sample is stale")
            : kind == "unavailable" ? i18n("Unavailable; check the provider and access permissions")
            : safe(reading.value("status").toString().toStdString());
        auto text = safe(reading.value("text").toString().toStdString());
        if (text == "true") text = i18n("Yes");
        else if (text == "false") text = i18n("No");
        else if (text == "normal") text = i18n("Normal");
        const auto value = reading.value("value");
        values[it.key()] = QVariantMap{{"value", value.isDouble() ? value.toVariant() : QVariant{}},
            {"text", text}, {"status", status}};
    }
    if(catalog!=sensors_){sensors_=catalog;emit devicesChanged();}
    state_={{"sensorValues",values}};
    message_=catalog.isEmpty()?i18n("No sensor readings were returned by the provider."):QString();++revision_;emit changed();
}
void KernelManager::selectSensor(const QString &id) {
    const auto selection = id.toUtf8();
    if (uke_qt_monitor_select_sensor(monitor_.get(), history_.get(),
            reinterpret_cast<const std::uint8_t *>(selection.constData()), selection.size())) {
        if (!fixture_.enabled) {
            auto values = state_.value("sensorValues").toMap();
            values.remove(selectedSensor_);
            state_["sensorValues"] = values;
        }
        selectedSensor_ = id;
        ++sensorSelectionRevision_;
        ++revision_;
        emit changed();
        if (!fixture_.enabled && !selectedSensor_.isEmpty() && !sensors_.isEmpty())
            refresh();
    }
}
QString KernelManager::format(const QVariant &value,const QString &unit)const{bool ok=false;const auto n=value.toDouble(&ok);return value.isValid()&&!value.isNull()&&ok&&std::isfinite(n)?QLocale().toString(n,'f',unit=="MHz"?1:unit=="%"?0:2)+(unit.isEmpty()?QString():" "+unit):i18n("Not reported");}
QString KernelManager::current(const QString &id,const QString &field)const{for(const auto &v:devices_){const auto d=v.toMap();if(d.value("id").toString()==id)return d.value(field).toString();}return {};}
QVariantList KernelManager::choices(const QString &id,const QString &field)const {
    QVariantList out;for(const auto &v:devices_) {const auto d=v.toMap();if(d.value("id").toString()!=id)continue;
        const bool cpu=d.value("kind").toString()=="cpu";const auto list=d.value(field=="governor"?"governors":"frequencies").toList();
        for(const auto &n:list){const auto s=n.toString();if(field=="governor"&&s=="userspace")continue;out<<QVariantMap{{"title",field=="governor"?s:format(s.toDouble()/(cpu?1000:1000000),"MHz")},{"value",s}};}
    }return out;
}
QVariantMap KernelManager::plot(const QString &metric, int seconds, double maximum) const {
    const auto name = metric.toUtf8();
    const std::unique_ptr<char, decltype(&uke_qt_text_drop)> report(uke_qt_timeline_plot(
        history_.get(), reinterpret_cast<const std::uint8_t *>(name.constData()), name.size(),
        seconds, maximum, interval()), uke_qt_text_drop);
    return report ? QJsonDocument::fromJson(QByteArray(report.get())).object().toVariantMap() : QVariantMap{};
}
void KernelManager::dismissReview(){review_.clear();emit reviewChanged();}
bool KernelManager::prepare(const QString &id,const QString &field,const QString &value) {
    if (write_) return false;
    outcome_.clear();
    QVariantMap d;
    for(const auto &v:devices_)if(v.toMap().value("id").toString()==id)d=v.toMap();
    const auto error=frequencyRefusal(QJsonObject::fromVariantMap(d),field,value);
    if(!error.isEmpty()){message_=reason(error);emit changed();return false;}
    const auto display=[&](const QString &v){return field=="governor"?v:v=="0"?i18n("Driver default"):format(v.toDouble()/(d.value("kind").toString()=="cpu"?1000:1000000),"MHz");};
    review_={{"id",id},{"kind",d.value("kind")},{"name",d.value("name")},{"field",field},{"value",value},{"before",display(d.value(field).toString())},{"after",display(value)},
       {"minimum",d.value("minimum")},{"maximum",d.value("maximum")},{"governor",d.value("governor")},
       {"token",QUuid::createUuid().toString(QUuid::WithoutBraces)},{"blocked",fixture_.enabled||restricted_}};emit reviewChanged();return true;
}
bool KernelManager::apply(const QString &token) {
    if (write_ || review_.isEmpty() || restricted_ || fixture_.enabled)
        return false;
    QJsonObject device;
    const auto id = review_.value("id").toString();
    for (const auto &item : devices_) {
        const auto candidate = item.toMap();
        if (candidate.value("id").toString() == id) {
            device = {{"id", id}, {"minimum", QJsonValue::fromVariant(candidate.value("minimum"))},
                {"maximum", QJsonValue::fromVariant(candidate.value("maximum"))},
                {"governor", QJsonValue::fromVariant(candidate.value("governor"))}};
            break;
        }
    }
    const auto request = QJsonDocument(QJsonObject{
        {"review", QJsonObject::fromVariantMap(review_)}, {"current", device}, {"token", token},
    }).toJson(QJsonDocument::Compact);
    const auto launch = uke_qt_kernel_setting_start(
        reinterpret_cast<const std::uint8_t *>(request.constData()), request.size());
    if (launch.submission == UkeQtKernelSettingRefused)
        return false;
    if (launch.submission == UkeQtKernelSettingStale) {
        message_ = reason("settings_changed");
        dismissReview();
        emit changed();
        return false;
    }
    const auto generation = session().generation;
    if (!launch.job) {
        finishWrite(UkeQtKernelSettingFailed, {}, generation);
        return true;
    }
    write_.reset(launch.job);
    writeNotifier_ = std::make_unique<QSocketNotifier>(
        uke_qt_kernel_setting_fd(write_.get()), QSocketNotifier::Read, this);
    connect(writeNotifier_.get(), &QSocketNotifier::activated, this, [this, generation] {
        const auto result = uke_qt_kernel_setting_take(write_.get());
        if (result.outcome == UkeQtKernelSettingPending)
            return;
        const std::unique_ptr<char, decltype(&uke_qt_text_drop)> error(result.reason, uke_qt_text_drop);
        auto *notifier = writeNotifier_.release();
        notifier->setEnabled(false);
        notifier->disconnect(this);
        notifier->deleteLater();
        write_.reset();
        finishWrite(result.outcome, error ? QString::fromUtf8(error.get()) : QString{}, generation);
    });
    pause();
    return true;
}

void KernelManager::finishWrite(UkeQtKernelSettingOutcome outcome, const QString &error, unsigned generation) {
    dismissReview();
    if (session().generation == generation) {
        if (outcome == UkeQtKernelSettingConfirmed)
            outcome_ = i18n("The setting was read back and confirmed. It is not saved for the next boot.");
        else if (outcome == UkeQtKernelSettingRejected && !error.isEmpty())
            outcome_ = reason(error);
        else
            outcome_ = i18n("The request was not completed. Check authorization and refresh current settings.");
    }
    refresh();
    emit changed();
}
bool KernelManager::prepareResource(const QString &id,const QString &value) {
    if (write_) return false;
    QJsonObject setting;
    for(const auto &v:state_.value("controls").toList())if(v.toMap().value("id").toString()==id)setting=QJsonObject::fromVariantMap(v.toMap());
    const auto error=resourceRefusal(setting,value);
    if(!error.isEmpty()){message_=i18n("The requested value is unavailable or outside the advertised limits.");emit changed();return false;}
    review_={{"id",id},{"kind","resource"},{"field",setting.value("title").toString()},{"before",setting.value("value").toString()},{"after",value+" "+setting.value("unit").toString()},
        {"expected",setting.value("value").toString()},{"path",setting.value("path").toString()},{"value",value},
        {"token",QUuid::createUuid().toString(QUuid::WithoutBraces)},{"blocked",fixture_.enabled||restricted_}};
    emit reviewChanged();return true;
}
bool KernelManager::prepareApplication(const QString &unit,const QString &preset) {
    if(write_||!QStringList{"normal","priority","background","limited"}.contains(preset))return false;
    QVariantMap target;for(const auto &v:state_.value("applications").toList())if(v.toMap().value("unit").toString()==unit)target=v.toMap();if(target.isEmpty())return false;
    review_={{"id",target.value("title")},{"kind","application"},{"field",i18n("Application resource preset")},{"unit",unit},{"invocation",target.value("invocation")},{"fingerprint",target.value("fingerprint")},{"preset",preset},
        {"before",i18n("CPU weight %1; memory high %2",target.value("weight").toString(),target.value("memoryHigh").toString())},
        {"after",preset=="priority"?i18n("CPU weight 200; no memory high limit"):preset=="background"?i18n("CPU weight 25; no memory high limit"):preset=="limited"?i18n("CPU weight 100; memory high 1 GiB; CPU quota 50% only where supported"):i18n("CPU weight 100; no memory high limit or CPU quota")},
        {"token",QUuid::createUuid().toString(QUuid::WithoutBraces)},{"blocked",fixture_.enabled||restricted_}};emit reviewChanged();return true;
}
QString KernelManager::sessionReport(bool includeSamples) const {
    const std::unique_ptr<char, decltype(&uke_qt_text_drop)> events(uke_qt_monitor_events(monitor_.get()), uke_qt_text_drop);
    const auto recent = events ? QJsonDocument::fromJson(QByteArray(events.get())).array() : QJsonArray{};
    const auto request = QJsonDocument(QJsonObject{
        {"heading", i18n("Senemos Kernel Manager — session observations")},
        {"page", i18n("Page: %1", QString::fromLatin1(session().page))},
        {"sections", QJsonValue::fromVariant(state_.value("sections"))},
        {"events", localizedEvents(recent)},
        {"samples", i18n("Session samples: elapsed seconds, metric, value")},
    }).toJson(QJsonDocument::Compact);
    const std::unique_ptr<char, decltype(&uke_qt_text_drop)> report(uke_qt_session_report(
        history_.get(), reinterpret_cast<const std::uint8_t *>(request.constData()), request.size(),
        includeSamples), uke_qt_text_drop);
    return report ? QJsonDocument::fromJson(QByteArray(report.get())).object().value("report").toString() : QString{};
}

QString KernelManager::summary() const { return sessionReport(false); }

bool KernelManager::exportReport(const QUrl &url) {
    if(!url.isLocalFile()||url.toLocalFile().isEmpty())return false;
    QSaveFile out(url.toLocalFile());
    const auto bytes = sessionReport(true).toUtf8();
    const bool success = !bytes.isEmpty() && out.open(QIODevice::WriteOnly)
        && out.setPermissions(QFileDevice::ReadOwner | QFileDevice::WriteOwner)
        && out.write(bytes) == bytes.size() && out.commit();
    outcome_=success?i18n("The bounded session report was saved locally."):i18n("The report could not be saved. Choose a writable local file.");emit changed();return success;
}
}
