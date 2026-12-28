// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include "torch-events.hpp"
#include "native.hpp"
#include <QtConcurrentRun>
#include <KLocalizedString>
#include <QNetworkInterface>
#include <QProcess>
#include <QFileInfo>
#include <QGuiApplication>
#include <QStorageInfo>
#include <QLibraryInfo>
#include <QSet>
#include <algorithm>
#include <cmath>
#include <memory>
namespace uq {
QByteArray platformDeviceInventory();
namespace {
QString unknown() { return i18n("Not reported"); }
QString value(const QJsonValue &v) {
  if(v.isNull() || v.isUndefined()) return unknown();
  if(v.isBool()) return v.toBool()?i18n("Yes"):i18n("No");
  if(v.isDouble()) return QLocale().toString(v.toDouble(),'g',8);
  if(v.isString()) {
    const QMap<QString,QString> states{{"Full",i18n("Full")},{"Charging",i18n("Charging")},{"Discharging",i18n("Discharging")},{"Unknown",unknown()},{"auto",i18n("Automatic")},{"on",i18n("On")},{"off",i18n("Off")}};
    return states.value(v.toString(),safe(v.toString().left(500).toStdString()));
  }
  return unknown();
}
QVariantMap row(const QString &name,const QString &text,double progress=-1,bool primary=false) {
  return {{"title",name},{"value",text},{"progress",progress},{"primary",primary||progress>=0}};
}
QString bytes(double n) { return QLocale().formattedDataSize(qint64(n)); }
QJsonObject component(const QJsonObject &data) {
  const auto components=data.value("components").toArray();
  return components.isEmpty()?data:components.first().toObject().value("data").toObject();
}
}
QVariantList informationRows(const QString &id,const QJsonObject &data) {
  QVariantList rows;
  const auto d=component(data);
  if(id.startsWith("battery.") && id!="battery.protocol") {
    const auto readings=data.value("readings").toObject();
    const bool coherent=data.value("provider_verified").toBool() && data.value("snapshot_coherent").toBool();
    if(id=="battery.cells") {
      if(!coherent) {
        rows<<row(i18n("Cell readings"),i18n("Battery telemetry is currently unavailable"));
        return rows;
      }
      const auto topology=data.value("reported_cell_topology").toObject();
      rows<<row(i18n("Cell readings"),i18n("The battery driver reports pack voltage only"));
      if(!topology.value("qualified").toBool())
        return rows;
      const auto series=topology.value("series_cells").toInt();
      const auto parallel=topology.value("parallel_cells").toInt();
      if(series>0 && parallel>0)
        rows<<row(i18n("Verified cell configuration"),i18n("%1 series × %2 parallel",series,parallel));
      return rows;
    }
    auto measure=[&](const char *key,const QString &title,const char *unit,double scale,const QString &suffix,bool level=false) {
      const auto r=readings.value(key).toObject();const auto v=r.value("value");
      const auto validity=r.value("validity").toString();
      const auto n=v.toDouble()/scale;
      const bool valid=coherent && validity!="stale" && validity!="invalid" && validity!="unavailable" && r.value("errno").toInt(-1)==0 && r.value("unit").toString()==unit && v.isDouble() && std::isfinite(n) && (!level||(n>=0&&n<=100));
      rows << row(title,valid?QLocale().toString(n,'f',scale==1?0:1)+suffix:unknown(),valid&&level?n/100:-1);
    };
    if(id=="battery.status") {
      measure("battery.capacity",i18n("Battery level"),"percent",1," %",true);
      auto state=row(i18n("Reported battery state"),coherent?value(readings.value("battery.status").toObject().value("value")):unknown());
      state["key"]="battery-state";
      rows<<state;
      measure("battery.temp",i18n("Temperature"),"deciC",10," °C");
      measure("battery.current_now",i18n("Battery current"),"uA_positive_into_battery",1000," mA");
      measure("battery.voltage_now",i18n("Battery pack voltage"),"uV",1000000," V");
      rows << row(i18n("Measurement basis"),i18n("Reported by the battery provider; sample age may be unknown"));
      for(int i=3;i<rows.size();++i){auto r=rows[i].toMap();r["detail"]=true;rows[i]=r;}
    } else {
      if(id=="battery.health") {
        rows << row(i18n("Reported hardware cycles"),value(data.value("battery.cycle_count").toObject().value("value")));
        const auto h=data.value("health").toObject();
        rows << row(i18n("Qualified capacity retention"),h.value("learned_capacity_qualified").toBool()&&h.value("capacity_retention_percent").isDouble()?value(h.value("capacity_retention_percent"))+" %":unknown());
        for(const auto &key:{"battery.charge_full","battery.charge_full_design"}) {
          const auto capacity=data.value(key).toObject();
          const bool valid=coherent&&capacity.value("value").isDouble()&&capacity.value("unit").toString()=="uAh"&&capacity.value("errno").toInt(-1)==0;
          rows<<row(QString(key).endsWith("design")?i18n("Reported design capacity"):i18n("Reported full capacity"),valid?QLocale().toString(capacity.value("value").toDouble()/1000,'f',0)+" mAh":unknown());
        }
      }
      rows << row(i18n("Individual cell health"),i18n("Not measured by this provider"));
    }
    return rows;
  }
  if(id=="flashlight.status") {
    const auto f=data.value("flashlight").toObject();
    rows<<row(i18n("Current state"),f.value("on").isBool()?(f.value("on").toBool()?i18n("On"):i18n("Off")):unknown(),-1,f.value("on").isBool());
    rows<<row(i18n("Applied brightness"),f.value("brightness_percent").isDouble()?value(f.value("brightness_percent"))+" %":unknown());
    rows<<row(i18n("Available"),value(f.value("available")));
    return rows;
  }
  if(id=="battery.protocol") {
    rows<<row(i18n("Reported USB type"),value(data.value("reported_usb_type")));
    rows<<row(i18n("Negotiated protocol"),value(data.value("negotiated_protocol")));
    rows<<row(i18n("Negotiated PD revision"),value(data.value("negotiated_pd_revision")));
    const auto contract=data.value("pd_contract").toObject();
    if (contract.value("available") == QJsonValue(true)
        && contract.value("fixed_supply_decoded") == QJsonValue(true)
        && contract.value("source") == QJsonValue(QStringLiteral("ucsi_firmware_cache"))
        && contract.value("electrical_measurement") == QJsonValue(false)) {
      const auto voltage=contract.value("voltage_uv").toInteger();
      const auto current=contract.value("operating_current_ua").toInteger();
      const auto power=contract.value("contract_operating_power_uw").toInteger();
      if (voltage>0 && voltage<=51'150'000 && current>0 && current<=10'230'000
          && power>0 && power==voltage*current/1'000'000) {
        const auto locale=QLocale();
        auto operatingPoint=row(i18n("Contract operating point"),i18nc("Voltage and current",
          "%1 V · %2 A",locale.toString(voltage/1'000'000.0,'f',2),locale.toString(current/1'000'000.0,'f',2)));
        operatingPoint["key"]="pd-operating-point";
        rows<<operatingPoint;
        auto contractPower=row(i18n("Contract operating power"),
          i18nc("Power in watts","%1 W",locale.toString(power/1'000'000.0,'f',2)));
        contractPower["key"]="pd-operating-power";
        rows<<contractPower;
      }
    }
    return rows;
  }
  if(id=="sensors.list") {
    for(const auto &entry:data.value("readings").toArray()) {
      if(rows.size()>=24)break;
      const auto r=entry.toObject();const auto label=safe(r.value("label").toString().left(120).toStdString());
      if(!label.isEmpty())rows<<row(label,r.value("value").isNull()||r.value("value").isUndefined()?value(r.value("status")):value(r.value("value"))+" "+safe(r.value("unit").toString().left(32).toStdString()));
    }
    return rows;
  }
  if(id=="overview.storage") {
    const auto capacity=d.value("root_capacity_bytes"), available=d.value("root_available_bytes");
    if(capacity.isDouble()&&available.isDouble()&&capacity.toDouble()>0&&available.toDouble()>=0&&available.toDouble()<=capacity.toDouble()) {
      const auto used=capacity.toDouble()-available.toDouble();
      rows << row(i18n("Used storage"),bytes(used)+" / "+bytes(capacity.toDouble()),used/capacity.toDouble());
      rows << row(i18n("Available storage"),bytes(available.toDouble()));
    }
    return rows;
  }
  if(id=="overview.workload") {
    const auto mem=d.value("meminfo").toString().left(16000);
    auto read=[&](const QString &key)->double {
      const auto m=QRegularExpression("(?:^|\\n)"+key+":\\s+([0-9]+) kB(?:\\n|$)").match(mem);
      return m.hasMatch()?m.captured(1).toDouble()*1024:-1;
    };
    const auto total=read("MemTotal"),available=read("MemAvailable");
    if(total>0&&available>=0&&available<=total) {
      rows << row(i18n("Memory in use"),bytes(total-available)+" / "+bytes(total),(total-available)/total);
      rows << row(i18n("Available memory"),bytes(available));
      rows << row(i18n("Memory accounting"),i18n("Available memory includes reclaimable cache"));
    }
    return rows;
  }
  // Deliberately selected human facts. Paths, UUIDs, raw transport data and
  // arbitrary object keys remain in the expert observation view.
  const QMap<QString,QString> labels{
    {"automatic_brightness",i18n("Automatic brightness")},{"rotation",i18n("Automatic rotation")},
    {"rotation_policy",i18n("Rotation policy")},{"output",i18n("Display output")},
    {"selected",i18n("Selected channel")},{"pending",i18n("Pending operation")},
    {"channel",i18n("Channel")},{"running_kernel",i18n("Running kernel")},
    {"reported_feature_enabled",i18n("Reported charging feature")},
    {"reported_start_percent",i18n("Reported start threshold")},{"reported_end_percent",i18n("Reported end threshold")},
    {"configuration_readback_verified",i18n("Settings readback verified")},
    {"physical_charge_stopped",i18n("Physical charge stop verified")},
    {"profile_qualified",i18n("Charging profile qualified")},{"control_profile_qualified",i18n("Charging profile qualified")},
    {"threshold_admission_ready",i18n("Threshold requests admitted")},{"automatic_admission_ready",i18n("Automatic requests admitted")},
    {"ready",i18n("Provider ready")},{"available",i18n("Available")},{"supported",i18n("Supported")},
    {"enabled",i18n("Enabled")},{"brightness",i18n("Brightness")},{"brightness_percent",i18n("Reported level")},{"percent",i18n("Reported level")},
    {"color",i18n("Colour")},{"policy",i18n("Policy")},{"mode",i18n("Mode")},
    {"product",i18n("Accessory")},{"manufacturer",i18n("Manufacturer")},{"name",i18n("Name")},
    {"role",i18n("Data role")},{"interface",i18n("Network interface")},{"selection",i18n("Microphone preference")},
    {"description",i18n("Description")},{"status",i18n("Status")},{"reason",i18n("Provider explanation")},
    {"radio",i18n("Radio state")},{"powered",i18n("Radio state")},{"state",i18n("Reported state")},{"usb_type",i18n("Reported USB type")},
    {"connector",i18n("Display connector")},{"active",i18n("Active")},{"bits_per_component",i18n("Bits per colour component")},
    {"current_slot",i18n("Running slot")},{"next_boot_slot",i18n("Next boot slot")},
    {"microphone",i18n("Microphone")},{"label",i18n("Label")},{"connected",i18n("Connected")}
  };
  QSet<QPair<QString,QString>> shown;
  std::function<void(const QJsonValue &,int)> walk=[&](const QJsonValue &v,int depth) {
    if(depth>6||rows.size()>=24)return;
    if(v.isObject()) {
      const auto o=v.toObject();
      for(auto it=o.begin();it!=o.end()&&rows.size()<24;++it) {
        if(labels.contains(it.key())&&(it.value().isNull()||it.value().isBool()||it.value().isDouble()||it.value().isString())) {
          const auto fact=qMakePair(labels.value(it.key()),value(it.value()));
          if(!shown.contains(fact)) {
            shown.insert(fact);
            rows << row(fact.first,fact.second);
          }
        }
        else if(it.value().isObject()||it.value().isArray()) walk(it.value(),depth+1);
      }
    } else if(v.isArray()) {int count=0;for(const auto &item:v.toArray()) {if(++count>16)break;walk(item,depth+1);}}
  };
  walk(d,0);return rows;
}
Settings::Settings(Fixture f,QObject *parent,bool restricted):QObject(parent),fixture_(std::move(f)),restricted_(restricted),audioOutputs_(restricted,fixture_.enabled),audioPriorities_(restricted,fixture_.enabled),nfc_(fixture_.enabled,this,restricted),manager_(fixture_,this,restricted) {
  torchUpdate_.setSingleShot(true);
  torchUpdate_.setInterval(50);
  connect(&torchUpdate_, &QTimer::timeout, this, [this] {
    if (torchDirty_ && !flashlightJob_ && torchEvents_) refresh();
  });
  connect(&chargeTelemetry_, &ChargeTelemetry::changed, this, [this] {
    const auto source = chargeTelemetry_.state().value("wiredSource").toString();
    if (source == wiredChargingSource_) return;
    wiredChargingSource_ = source;
    pdContractSource_.clear();
    pumpObservationSource_.clear();
    if (!source.isEmpty() && topic_ && topic_->id == "charging" && !restricted_) {
      uke_qt_settings_reads_charging_sources(reads_.get());
      next();
    }
    emit changed();
  });
  connect(&deviceInventory_,&QFutureWatcher<QByteArray>::finished,this,[this] {
    deviceBoard_=deviceInventory_.result();
    deviceInventoryLoading_=false;
    emit deviceInformationChanged();
  });
  connect(&videoRefreshJob_, &QProcess::stateChanged, this, &Settings::videoRefreshChanged);
  connect(&videoRefreshJob_, &QProcess::finished, this, [this](int code, QProcess::ExitStatus status) {
    if (status != QProcess::NormalExit || code != 0)
      videoRefreshError_ = i18n("The video could not be played with a matching refresh rate.");
    emit videoRefreshChanged();
  });
  connect(&videoRefreshJob_, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
    if (error == QProcess::FailedToStart) {
      videoRefreshError_ = i18n("The video player could not be started.");
      emit videoRefreshChanged();
    }
  });
  storageCopyJob_.setStandardInputFile(QProcess::nullDevice());
  storageCopyJob_.setStandardOutputFile(QProcess::nullDevice());
  const auto collectCopyError = [this] {
    const auto details = storageCopyJob_.readAllStandardError();
    storageCopyError_ += details.left(1024 - storageCopyError_.size());
  };
  connect(&storageCopyJob_, &QProcess::readyReadStandardError, this, collectCopyError);
  connect(&storageCopyJob_, &QProcess::stateChanged, this, &Settings::storageCopyChanged);
  connect(&storageCopyJob_, &QProcess::finished, this, [this, collectCopyError](int code, QProcess::ExitStatus status) {
    collectCopyError();
    const bool archive = storageTransfer_ == StorageTransfer::Archive;
    if (status == QProcess::NormalExit && code == 0)
      storageCopyMessage_ = archive ? i18n("Archive created.") : i18n("File copied.");
    else if (storageCopyCancelled_)
      storageCopyMessage_ = archive ? i18n("Archive canceled.") : i18n("Copy canceled.");
    else {
      const auto detail = QString::fromLocal8Bit(storageCopyError_).trimmed();
      storageCopyMessage_ = archive ? i18n("The archive could not be created.") : i18n("The file could not be copied.");
      if (!detail.isEmpty())
        storageCopyMessage_ = detail;
    }
    emit storageCopyChanged();
  });
  connect(&storageCopyJob_, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
    if (error == QProcess::FailedToStart) {
      storageCopyMessage_ = storageTransfer_ == StorageTransfer::Archive
          ? i18n("The Uke background archive command could not be started.")
          : i18n("The Uke background copy command could not be started.");
      emit storageCopyChanged();
    }
  });
  simulated_.setSingleShot(true);
  connect(&simulated_,&QTimer::timeout,this,[this] {finish(fixture_.result(currentRead().toStdString()));});
}
Settings::~Settings() {
  disconnect(&faceUnlockJob_, nullptr, this, nullptr);
  if (faceUnlockJob_.state() != QProcess::NotRunning) {
    faceUnlockJob_.closeWriteChannel();
    faceUnlockJob_.terminate();
    faceUnlockJob_.waitForFinished(500);
  }
  disconnect(&storageCopyJob_, nullptr, this, nullptr);
  if (storageCopyJob_.state() != QProcess::NotRunning) {
    storageCopyJob_.kill();
    storageCopyJob_.waitForFinished(500);
  }
  disconnect(&videoRefreshJob_, nullptr, this, nullptr);
  if (videoRefreshJob_.state() != QProcess::NotRunning) {
    videoRefreshJob_.terminate();
    if (!videoRefreshJob_.waitForFinished(250)) {
      videoRefreshJob_.kill();
      videoRefreshJob_.waitForFinished(500);
    }
  }
  stop();
}
QVariantMap Settings::topic()const {
  if(!topic_)return {};
  auto map=topicMap(*topic_);
  bool admitted=true;
  if(topic_->id=="charging") {
    const auto a=data_.value("kernel.charging").value("admission").toObject();
    admitted=!busy()&&!errors_.contains("kernel.charging")&&(a.value("threshold_admission_ready").toBool()||a.value("automatic_admission_ready").toBool()||a.value("standard_client_admission_ready").toBool());
    const auto reason=a.value("reason").toString();
    map["blockedReason"]=reason=="control_profile_unqualified"?i18n("This kernel's charging profile has not been qualified for changes. Saved firmware thresholds can still be read. Installing a qualified provider is required before changing the limit."):i18n("Charging changes are not admitted. Check the provider information below and refresh; the charging helper retains its own checks.");
  }
  if(topic_->id=="kernel") {
    admitted=!busy()&&!errors_.contains("update.status")&&data_.value("update.status").value("complete").toBool();
    map["blockedReason"]=i18n("Boot metadata is incomplete. Slot changes require consistent recovery checks; the reported status remains visible.");
  }
  map["canApply"]=admitted;return map;
}
QVariantList Settings::topics(int area,const QString &search)const {
  QVariantList out;
  for(const auto &t:settingTopics()) {
    if(area>=0&&(t.area!=area || t.id=="changelog"))continue;
    bool matches=true;
    for(const auto &word:search.simplified().split(' ',Qt::SkipEmptyParts)) {
      QString hay=t.id+" "+t.title+" "+t.subtitle;
      const QMap<QString,QString> aliases{{"battery","pil batarya güç geçmiş"},{"charging","pil batarya güç geçmiş sağlık şarj sınır politika uyku"},{"health","sağlık döngü kapasite"},{"kernel","çekirdek slot açılış"},{"updates","güncelleme yazılım kanal"},{"storage","depolama alan"},{"memory","bellek ram"},{"flashlight","fener ışık"},{"sound","ses mikrofon"},{"display","ekran parlaklık döndürme Miracast"}};
      hay+=' '+aliases.value(t.id);
      for(const auto &id:t.reads+t.changes)try{const auto &a=action(id.toStdString());hay+=' '+QString::fromStdString(a.id+" "+a.title.en+" "+a.title.tr+" "+a.description.en+" "+a.description.tr);}catch(const std::exception &){}
      if(!hay.contains(word,Qt::CaseInsensitive))matches=false;
    }
    if(matches)out<<topicMap(t);
  }
  return out;
}
QString Settings::summary(int area)const {
  for(const auto &t:settingTopics())if(t.area==area)
    for(const auto &id:t.reads)if(data_.contains(id)&&!errors_.contains(id)) {
      const auto rows=informationRows(id,data_.value(id));
      if(!rows.isEmpty()) {
        const auto r=rows.first().toMap();
        if (r.value("primary").toBool())
          return i18n("%1: %2",r.value("title").toString(),r.value("value").toString());
      }
    }
  return {};
}
QVariantList Settings::information()const {
  QVariantList out;if(!topic_)return out;
  for(const auto &id:topic_->reads) {
    if(id=="channel.status"||id=="usb.status"||id=="charge.night-status")continue;
    if(id=="update.status"&&!bootReport().isEmpty())continue;
    const bool kernel=id.startsWith("kernel.");
    const bool cached=data_.contains(id);
    const bool failed=errors_.contains(id);
    const bool loading=currentRead()==id;
    QString title=topic_->title;
    if(id=="battery.cells")
      title=i18n("Battery cells");
    else if(id=="battery.status" && topic_->id=="charging")
      title=i18n("Battery status");
    else if(!kernel) {
      try { title=friendlyTitle(action(id.toStdString())); } catch(const std::exception &) {}
    }
    QVariantList sections;
    if(cached && kernel) {
      const auto snapshot = data_.value(id);
      const bool showWired = id != "kernel.charging-observations" || fixture_.enabled ||
          (!failed && !wiredChargingSource_.isEmpty() &&
           pumpObservationSource_ == wiredChargingSource_);
      sections=kernelInformationSections(id,snapshot,showWired);
    }
    if(sections.isEmpty()) {
      auto rows=cached && !kernel ? informationRows(id,data_.value(id)) : QVariantList{};
      QVariantMap card{{"key",id},{"title",title},{"rows",rows}};
      if (id=="battery.protocol" && topic_->id=="charging") {
        if (!fixture_.enabled && (failed || wiredChargingSource_.isEmpty() ||
                                  pdContractSource_ != wiredChargingSource_))
          continue;
        rows.removeIf([](const QVariant &entry) {
          return !entry.toMap().value("key").toString().startsWith("pd-");
        });
        if (rows.isEmpty())
          continue;
        card["key"]="charging-pd-contract";
        card["title"]=i18n("USB Power Delivery contract");
        card["rows"]=rows;
        if (!stamps_.value(id).isEmpty())
          card["note"]=i18n("Last read at %1.",stamps_.value(id));
      }
      if(rows.isEmpty()) {
        card["message"]=loading?i18n("Reading…"):failed?errors_.value(id):
                        uke_qt_settings_reads_waiting(reads_.get(), id.toUtf8().constData())?i18n("Waiting to read…"):cached?i18n("No summary available. Open Technical Tools for the original output."):i18n("Not checked");
      }
      sections<<card;
    }
    for(const auto &section:sections) {
      auto card=section.toMap();
      card["id"]=id;
      card["stamp"]=stamps_.value(id);
      card["stale"]=failed && cached && !card.value("rows").toList().isEmpty();
      card["failed"]=failed;
      card["loading"]=loading && !cached;
      out<<card;
    }
  }
  return out;
}
QVariantMap Settings::bootReport()const {
  if(!topic_||topic_->id!="kernel")return {};
  const auto d=data_.value("update.status");
  if(d.value("schema").toString()!="org.uke.control.update-status.v1"||!d.value("available").toBool())
    return {};
  auto report=d.toVariantMap();
  report["stale"]=errors_.contains("update.status");
  report["stamp"]=stamps_.value("update.status");
  return report;
}
void Settings::setChargingVisible(bool visible) {
  chargeTelemetry_.setActive(visible && !fixture_.enabled && topic_ && topic_->id=="charging");
}
bool Settings::chargeMiFc2Unavailable() const {
  const auto data=data_.value("charge.protocols");
  return !errors_.contains("charge.protocols") &&
      data.value("mi_fc2_authentication_reason").toString()=="genuine_native_authentication_and_session_backend_missing";
}
QStringList Settings::supportedChargeProtocols() const {
  QStringList protocols;
  const auto declared=data_.value("charge.protocols").value("manufacturer_tablet_protocols").toArray();
  for (const auto &entry : declared) {
    const auto protocol=entry.toObject();
    const auto name=protocol.value("protocol").toString();
    if (protocol.value("manufacturer_declared").toBool() && !name.isEmpty() && name.size()<=24)
      protocols<<safe(name.toStdString());
  }
  return protocols;
}
QVariantMap Settings::chargingThresholds() const {
  const auto data=data_.value("kernel.charging");
  const auto saved=data.value("settings").toObject();
  const auto admission=data.value("admission").toObject();
  const int start=saved.value("reported_start_percent").toInt(-1);
  const int stop=saved.value("reported_end_percent").toInt(-1);
  const bool observed=saved.value("firmware_get_complete").toBool() &&
      saved.value("exit_status").toInt(-1)==0;
  const bool valid=observed && start>=0 && start<stop && stop<=100;
  const bool stale=errors_.contains("kernel.charging") && observed;
  return {
      {"available",valid}, {"start",start}, {"stop",stop},
      {"enabled",saved.value("reported_enabled").toVariant()},
      {"physicalStopVerified",saved.value("physical_charge_stopped").isBool() &&
                              saved.value("physical_charge_stopped").toBool()},
      {"stale",stale}, {"stamp",stamps_.value("kernel.charging")},
      {"applying",chargeThresholdJob_ != nullptr},
      {"applyMessage",chargeThresholdMessage_}, {"applyFailed",chargeThresholdFailed_},
      {"profileUnqualified",admission.value("reason").toString()=="control_profile_unqualified"},
      {"admitted",observed && !stale && !busy() && !chargeThresholdJob_ &&
          (valid || (start==0 && stop==0 && saved.value("reported_enabled")==QJsonValue(false))) &&
          admission.value("threshold_admission_ready").toBool()}
  };
}
QVariantMap Settings::nightChargingSchedule() const {
  const auto id = QStringLiteral("charge.night-status");
  const auto report = data_.value(id);
  if (report.value("schema_version").toInt(-1) != 1 ||
      report.value("kind").toString() != QStringLiteral("uke_charge_night_schedule"))
    return {};

  const auto flag = [&report](const QString &name) {
    const auto value = report.value(name);
    return value.isBool() ? QVariant(value.toBool()) : QVariant();
  };
  return {{"reported", true},
          {"available", flag("available")},
          {"enabled", flag("enabled")},
          {"active", flag("active")},
          {"stale", errors_.contains(id)},
          {"reading", currentRead() == id}};
}
bool Settings::verifiedChargingThresholds(const QJsonObject &reply, int start, int end) {
  const auto bytes = QJsonDocument(reply).toJson(QJsonDocument::Compact);
  return uke_qt_charge_thresholds_verified(reinterpret_cast<const std::uint8_t *>(bytes.constData()), bytes.size(), start, end);
}
bool Settings::applyChargingThresholds(const QString &start, const QString &end) {
  if (fixture_.enabled || restricted_ || chargeThresholdJob_)
    return false;

  const auto first = start.toUtf8(), last = end.toUtf8();
  chargeThresholdJob_.reset(uke_qt_charge_apply_start(
      reinterpret_cast<const std::uint8_t *>(first.constData()), first.size(),
      reinterpret_cast<const std::uint8_t *>(last.constData()), last.size()));
  chargeThresholdMessage_ = i18n("Applying charging thresholds…");
  chargeThresholdFailed_ = false;
  watchSettingJob(chargeThresholdJob_, chargeThresholdNotifier_, [this, start, end](UkeQtSettingOutcome outcome) {
    chargeThresholdFailed_ = outcome != UkeQtSettingConfirmed && outcome != UkeQtSettingCancelled;
    if (outcome == UkeQtSettingConfirmed)
      chargeThresholdMessage_ = i18n("The firmware confirmed %1% to %2%.", start, end);
    else if (outcome == UkeQtSettingCancelled)
      chargeThresholdMessage_ = i18n("Administrator authentication was cancelled.");
    else if (outcome == UkeQtSettingAgentUnavailable)
      chargeThresholdMessage_ = i18n("Administrator authentication is unavailable.");
    else if (outcome == UkeQtSettingAdmissionDenied)
      chargeThresholdMessage_ = i18n("The device’s charging protection conditions prevent changing the thresholds.");
    else
      chargeThresholdMessage_ = i18n("The new charging thresholds could not be confirmed.");

    if (outcome != UkeQtSettingCancelled && outcome != UkeQtSettingAgentUnavailable) {
      errors_["kernel.charging"] = i18n("Reading the current charging thresholds.");
      if (topic_ && topic_->id == "charging")
        refresh();
    }
    emit changed();
  });
  emit changed();
  return true;
}
void Settings::watchSettingJob(SettingJob &job, std::unique_ptr<QSocketNotifier> &notifier,
                               std::function<void(UkeQtSettingOutcome)> done) {
  if (!job) {
    done(UkeQtSettingFailed);
    return;
  }
  notifier = std::make_unique<QSocketNotifier>(uke_qt_setting_action_fd(job.get()), QSocketNotifier::Read, this);
  connect(notifier.get(), &QSocketNotifier::activated, this, [&job, &notifier, this, done = std::move(done)] {
    const auto outcome = uke_qt_setting_action_take(job.get());
    if (outcome == UkeQtSettingPending)
      return;
    auto *completed = notifier.release();
    completed->setEnabled(false);
    completed->disconnect(this);
    completed->deleteLater();
    job.reset();
    done(outcome);
  });
}
QVariantMap Settings::chargingThresholdLimits() const {
  QVariantMap limits;
  try {
    for (const auto &field : action("charge.thresholds").parameters) {
      if ((field.id=="start" || field.id=="end") && field.kind==Kind::integer
          && field.minimum <= field.maximum && field.maximum <= 100)
        limits[QString::fromStdString(field.id)]=QVariantMap{
            {"minimum",static_cast<int>(field.minimum)},{"maximum",static_cast<int>(field.maximum)}};
    }
  } catch (const std::exception &) {
    return {};
  }
  return limits;
}
QVariantList Settings::actionChoices(const QString &id,const QString &key) const {
  QVariantList choices;
  const bool turkish=QLocale().language()==QLocale::Turkish;
  try {
    for(const auto &parameter:action(id.toStdString()).parameters) {
      if(QString::fromStdString(parameter.id)!=key)continue;
      for(const auto &choice:parameter.choices)
        choices<<QVariantMap{{"title",QString::fromStdString(turkish?choice.title.tr:choice.title.en)},
                            {"value",QString::fromStdString(choice.value)}};
    }
  } catch(const std::exception &) {
    return {};
  }
  return choices;
}
QVariantMap Settings::flashlight() const {
  const auto document = QJsonDocument(data_.value("flashlight.status")).toJson(QJsonDocument::Compact);
  const auto view = uke_qt_flashlight_state(document.constData(), errors_.contains("flashlight.status"));
  return {
      {"available", view.available}, {"on", view.on},
      {"level", int(view.level)}, {"step", int(view.step)},
      {"pending", bool(flashlightJob_)}, {"error", flashlightError_}
  };
}
void Settings::invalidateFlashlight(bool present) {
  if (!torchEvents_) return;
  // Cancel just the obsolete page read. Never cancel a user-authorized
  // write to service an event from that write.
  if (currentRead() == "flashlight.status") stopReads();
  torchDirty_ = present;
  if (flashlightJob_) torchWriteStale_ = true;
  torchUpdate_.stop();
  data_.remove("flashlight.status");
  stamps_.remove("flashlight.status");
  if (present && !flashlightJob_) torchUpdate_.start();
  emit changed();
}
void Settings::setFlashlight(bool enabled) {
  requestFlashlight(false, enabled);
}
void Settings::setFlashlightBrightness(int percent) {
  const int step = flashlight().value("step").toInt();
  if ((step == 5 || step == 50) && percent >= step && percent <= 100 && percent % step == 0)
    requestFlashlight(true, static_cast<std::uint32_t>(percent));
}
void Settings::requestFlashlight(bool brightness, std::uint32_t value) {
  if(fixture_.enabled || restricted_ || !topic_ || topic_->id!="flashlight" || busy() ||
     flashlightJob_ || !flashlight().value("available").toBool())
    return;
  flashlightError_.clear();
  torchWriteStale_ = false;
  flashlightJob_.reset(uke_qt_flashlight_start(brightness, value));
  if (!flashlightJob_) {
    finishFlashlight(UkeQtFlashlightFailed);
    return;
  }
  flashlightNotifier_ = std::make_unique<QSocketNotifier>(uke_qt_flashlight_fd(flashlightJob_.get()), QSocketNotifier::Read, this);
  connect(flashlightNotifier_.get(), &QSocketNotifier::activated, this, [this] {
    const auto reply = uke_qt_flashlight_take(flashlightJob_.get());
    if (reply.status == UkeQtFlashlightPending)
      return;
    const std::unique_ptr<char, decltype(&uke_qt_text_drop)> report(reply.report, uke_qt_text_drop);
    auto *notifier = flashlightNotifier_.release();
    notifier->setEnabled(false);
    notifier->disconnect(this);
    notifier->deleteLater();
    flashlightJob_.reset();
    finishFlashlight(reply.status, report ? QJsonDocument::fromJson(QByteArray(report.get())).object() : QJsonObject{});
  });
  emit changed();
}

void Settings::finishFlashlight(UkeQtFlashlightStatus status, const QJsonObject &report) {
  const QString id = "flashlight.status";
  if (torchWriteStale_) {
    if (torchDirty_ && torchEvents_) torchUpdate_.start();
    emit changed();
    return;
  }
  if (status == UkeQtFlashlightDenied) {
    flashlightError_ = i18n("Flashlight controls require an active local session.");
  } else if (status == UkeQtFlashlightConfirmed) {
    if (currentRead() == id) stop();
    data_[id] = report;
    errors_.remove(id);
    updated_ = QDateTime::currentDateTime().toString(QLocale().timeFormat(QLocale::ShortFormat));
    stamps_[id] = updated_;
  } else {
    flashlightError_ = i18n("The flashlight service did not confirm the change. Refresh to check its state.");
    errors_[id] = flashlightError_;
  }
  emit changed();
}
QVariantMap Settings::displayLink() const {
  const QString id="display.profiles";
  const auto data=data_.value(id);
  if(data.value("schema").toString()!="org.uke.control.display.profiles.v1")
    return {};
  const auto link=data.value("observed_link").toObject();
  const auto ceiling=data.value("training_ceiling").toObject();
  const int rate=link.value("rate_khz").toInt();
  const int lanes=link.value("lanes").toInt();
  const int bpp=link.value("bpp").toInt();
  const auto dsc=data_.value("display.compression");
  const QMap<int,QString> rates{{162000,"RBR"},{270000,"HBR"},{540000,"HBR2"},{810000,"HBR3"}};
  return {
      {"rate",rates.value(rate)}, {"lanes",lanes}, {"bitsPerPixel",bpp},
      {"ceiling",ceiling.value("current").toString()}, {"canSetLanes",ceiling.value("available").toBool()},
      {"canSetCompression",dsc.value("control_available").toBool() && !errors_.contains("display.compression")},
      {"stale",errors_.contains(id)}
  };
}
QVariantMap Settings::displayPlan() const {
  if(displayPlanAction_.isEmpty())return {};
  const auto &id=displayPlanAction_;
  const bool scenario = !displayPlanScenario_.excluded.isEmpty();
  const bool pending = scenario ? displayPlanScenario_.pending :
      currentRead() == id || uke_qt_settings_reads_waiting(reads_.get(), id.toUtf8().constData());
  const auto data = scenario ? displayPlanScenario_.result : data_.value(id);
  const int depth = id.endsWith("10") ? 10 : 8;
  QVariantMap plan{{"pending", pending}, {"depth", depth}, {"connectors", displayPlanConnectors_},
      {"excluded", displayPlanScenario_.excluded}, {"canCompare", !fixture_.enabled}};
  if (pending) return plan;
  if ((!scenario && errors_.contains(id)) || data.value("schema") != "org.uke.control.display.plan.v1" ||
      data.value("rgb_bpc").toInt() != depth) {
    plan["error"] = scenario ? i18n("The comparison could not be read. Check all displays before trying again.") :
        errors_.value(id, i18n("The display mode budget could not be read."));
    return plan;
  }
  const QMap<QString,QString> reasons{
    {"within_known_budgets",i18n("Within the reported budget")},
    {"mode_width_exceeds_two_mixers",i18n("Mode is wider than two mixers support")},
    {"mixer_budget_exceeded",i18n("Too many mixers are needed with the other current modes")},
    {"requested_depth_exceeds_connector_limit",i18n("Connector does not support the selected colour depth")},
    {"driver_mst_unavailable",i18n("Driver has no multi-stream support")},
    {"sink_mst_unavailable",i18n("Display or dock has no multi-stream support")},
    {"mst_stream_budget_exceeded",i18n("Too many streams for this link")},
    {"active_stream_timing_unavailable",i18n("Timing is missing for another active stream")},
    {"link_budget_unavailable",i18n("The link budget is unavailable")},
    {"requires_dsc_negotiation",i18n("Requires display stream compression")},
    {"uncompressed_link_budget_exceeded",i18n("Uncompressed mode exceeds the link budget")},
    {"dsc_policy_unavailable",i18n("Display stream compression policy is unavailable")},
  };
  QVariantList outputs;
  for(const auto &cardValue:data.value("cards").toArray()) {
    const auto card=cardValue.toObject();
    for(const auto &outputValue:card.value("outputs").toArray()) {
      const auto output=outputValue.toObject();
      const bool builtin=output.value("kind").toString()=="DSI";
      const auto name=builtin?i18n("Built-in display"):i18n("External display");
      const int connector=output.value("id").toInt();
      QVariantList modes;
      for(const auto *category:{"options","requires_link_information_or_dsc","rejected"}) {
        for(const auto &modeValue:output.value(category).toArray()) {
          const auto mode=modeValue.toObject();
          const auto dimensions=i18n("%1 × %2 at %3 Hz",mode.value("width").toInt(),mode.value("height").toInt(),
              QLocale().toString(mode.value("refresh_millihertz").toDouble()/1000,'f',3));
          const auto reason=reasons.value(mode.value("reason").toString(),i18n("Budget result unavailable"));
          modes<<QVariantMap{{"title",dimensions},{"description",reason}};
        }
      }
      outputs<<QVariantMap{{"name",i18n("%1 · connector %2",name,connector)},{"modes",modes}};
    }
  }
  plan["available"]=true;
  plan["mixers"]=data.value("layer_mixers").toInt();
  const auto payload=data.value("dp_payload_kbps").toDouble();
  if(payload>0)plan["payload"]=i18n("%1 Gbit/s DisplayPort payload",QLocale().toString(payload/1000000,'f',2));
  plan["outputs"]=outputs;
  return plan;
}
void Settings::requestDisplayPlan(int depth) {
  if (!uke_qt_settings_reads_display_plan(reads_.get(), depth, topic_ && topic_->id == "usb")) return;
  ++displayPlanScenarioSerial_;
  displayPlanScenario_ = {};
  displayPlanAction_ = depth == 8 ? "display.plan-rgb8" : "display.plan-rgb10";
  next();
}
namespace {
QJsonObject runDisplayPlanScenario(int depth, const QVariantList &excluded) {
  QProcess process;
  process.setStandardErrorFile(QProcess::nullDevice());
  QStringList arguments{"--json", "display", "plan", QString::number(depth)};
  for (const auto &id : excluded) arguments << "--without" << id.toString();
  process.start(QStringLiteral("/usr/bin/ukectl"), arguments);
  if (!process.waitForStarted(1000)) return {};
  if (!process.waitForFinished(4000)) {
    process.kill();
    process.waitForFinished(500);
    return {};
  }
  const auto output = process.readAllStandardOutput();
  if (process.exitStatus() != QProcess::NormalExit || process.exitCode() || output.size() > 1024 * 1024)
    return {};
  const auto data = QJsonDocument::fromJson(output).object();
  const auto applied = data.value("excluded_connectors").toArray();
  if (data.value("schema") != "org.uke.control.display.plan.v1" || data.value("rgb_bpc").toInt() != depth ||
      !data.value("cards").isArray() || applied.size() != excluded.size())
    return {};
  for (const auto &id : excluded)
    if (!applied.contains(QJsonValue(id.toLongLong()))) return {};
  return data;
}
}
void Settings::requestDisplayPlanWithout(int depth, const QVariantList &requested) {
  if (!topic_ || topic_->id != "usb" || fixture_.enabled || busy() ||
      displayPlanScenarioJob_.isRunning() || displayPlanScenario_.pending ||
      (depth != 8 && depth != 10) || requested.isEmpty() || requested.size() > displayPlanConnectors_.size())
    return;

  QVariantList excluded;
  for (const auto &value : requested) {
    bool valid = false;
    const auto id = value.toLongLong(&valid);
    const auto match = std::any_of(displayPlanConnectors_.cbegin(), displayPlanConnectors_.cend(), [id](const auto &entry) {
      return entry.toMap().value("id").toLongLong() == id;
    });
    if (!valid || !match || excluded.contains(id)) return;
    excluded.append(id);
  }

  const auto serial = ++displayPlanScenarioSerial_;
  displayPlanAction_ = depth == 8 ? "display.plan-rgb8" : "display.plan-rgb10";
  displayPlanScenario_ = {excluded, {}, true};
  connect(&displayPlanScenarioJob_, &QFutureWatcher<QJsonObject>::finished, this, [this, serial] {
    if (displayPlanScenarioSerial_ != serial) return;
    displayPlanScenario_.result = displayPlanScenarioJob_.result();
    displayPlanScenario_.pending = false;
    emit changed();
  }, Qt::SingleShotConnection);
  displayPlanScenarioJob_.setFuture(QtConcurrent::run(runDisplayPlanScenario, depth, excluded));
  emit changed();
}
QVariantList Settings::linuxPartitions() const {
  QVariantList rows = storagePartitions_;
  const bool stale = errors_.contains("overview.storage");
  for (auto &entry : rows) {
    auto row = entry.toMap();
    row["stale"] = stale;
    entry = std::move(row);
  }
  return rows;
}
bool Settings::open(const QString &id) {
  const auto name=QStringList{"battery","health","charger","sleep"}.contains(id)?QStringLiteral("charging"):
      id=="external"||id=="serial"?QStringLiteral("usb"):id=="display-expert"?QStringLiteral("display"):id;
  close();for(const auto &t:settingTopics())if(t.id==name){
    topic_=&t;emit changed();refresh();
    if(name=="display") { readScreenBrightness(); watchDisplayOverlay(); refreshMotion(); }
    if(name=="changelog") loadChangelog();
    if(name=="system-errors" && systemErrors_.isEmpty()) scanSystemErrors();
    return true;
  }return false;
}
void Settings::refresh() {
  stopReads();notice_.clear();flashlightError_.clear();if(!topic_)return;
  if (topic_->id == "flashlight" && !fixture_.enabled && !restricted_) {
    torchDirty_ = false;
    torchUpdate_.stop();
    if (!torchEvents_) {
      torchEvents_ = std::make_unique<TorchEvents>(this);
      connect(torchEvents_.get(), &TorchEvents::ownerChanged, this, &Settings::invalidateFlashlight);
      connect(torchEvents_.get(), &TorchEvents::stateChanged, this, [this] { invalidateFlashlight(true); });
    }
  }
  QJsonArray cached;
  if (topic_->id == "about" && fixture_.enabled) {
    for (auto it = data_.constBegin(); it != data_.constEnd(); ++it)
      cached.append(it.key());
  }
  const auto request = QJsonDocument(QJsonObject{
      {"topic", topic_->id}, {"reads", QJsonArray::fromStringList(topic_->reads)}, {"cached", cached},
      {"simulation", fixture_.enabled}, {"inventoryKnown", !deviceBoard_.isEmpty() || deviceInventoryLoading_},
  }).toJson(QJsonDocument::Compact);
  const auto refresh = uke_qt_settings_reads_refresh(
      reads_.get(), reinterpret_cast<const std::uint8_t *>(request.constData()), request.size());
  if (refresh.inventory) {
    deviceInventoryLoading_ = true;
    deviceInventory_.setFuture(QtConcurrent::run(platformDeviceInventory));
    emit deviceInformationChanged();
  }
  next();
  if (refresh.monitor && topic_) manager_.open(topic_->id);
}
void Settings::stop() {
  if (flashlightJob_) torchWriteStale_ = true;
  torchEvents_.reset();
  torchUpdate_.stop();
  torchDirty_ = false;
  chargeTelemetry_.setActive(false);
  stopReads();
}
void Settings::stopReads() {
  miracast_.stop();
  manager_.pause();
  const auto stopped = currentRead();
  if (!stopped.isEmpty()) errors_[stopped] = i18n("Read stopped. Use Refresh to try again.");
  simulated_.stop();
  kernelNotifier_.reset();
  kernelRead_.reset();
  query_.reset();
  uke_qt_settings_reads_clear(reads_.get());
  stopHistoryRead();
  if(history_.value("busy").toBool()){history_["busy"]=false;history_["message"]=i18n("History read stopped");emit historyChanged();}
  emit changed();
}
void Settings::close() {
  ++sensorPage_;
  sensorSnapshotReady_ = false;
  sensorSamples_.clear();
  ++displayPlanScenarioSerial_;
  displayPlanScenario_ = {};
  displayPlanConnectors_.clear();
  stopDisplayOverlayWatch();
  stopScreenBrightness();
  stopLedPreview();
  stop();
  manager_.close();
  nfc_.clear();
  if (topic_ && topic_->id == "local-ai")
    localAi_.reset();
  topic_ = nullptr;
  displayPlanAction_.clear();
  notice_.clear();
  updated_.clear();
  emit changed();
}

void Settings::runLocalAi(const QUrl &model, const QString &prompt, bool vulkan,
                          int contextTokens, const QString &cacheFormat, const QString &gpuLayers) {
  if (topic_ && topic_->id == "local-ai" && !fixture_.enabled && !restricted_)
    localAi_.run(model, prompt, vulkan, contextTokens, cacheFormat, gpuLayers);
}
void Settings::startPressureTask(const QString &program, const QString &argumentLines, const QString &directory,
                                 const QString &foregroundPid, bool cpuPressure) {
  if (topic_ && topic_->id == "profiles" && !fixture_.enabled && !restricted_)
    pressureTask_.start(program, argumentLines, directory, foregroundPid, cpuPressure);
}

void Settings::pickPressureForegroundWindow() {
  if (topic_ && topic_->id == "profiles" && !fixture_.enabled && !restricted_)
    pressureTask_.pickForegroundWindow();
}

void Settings::startIoBudgetTask(const QString &program, const QString &argumentLines, const QString &directory,
                                const QString &budgetDirectory, int level) {
  if (topic_ && topic_->id == "profiles" && !fixture_.enabled && !restricted_)
    pressureTask_.startIoBudget(program, argumentLines, directory, budgetDirectory, level);
}

void Settings::inspectMedia(const QUrl &source) {
  if (topic_ && topic_->id == "immersive-media" && !fixture_.enabled && !restricted_)
    immersiveMedia_.inspect(source);
}

void Settings::playMedia(bool sdr, bool headphones) {
  if (topic_ && topic_->id == "immersive-media" && !fixture_.enabled && !restricted_)
    immersiveMedia_.play(sdr, headphones);
}

void Settings::convertHdrVideo(const QUrl &source, const QUrl &destination, const QString &extension, int bitrate) {
  if (topic_ && topic_->id == "hdr-conversion" && !fixture_.enabled && !restricted_)
    hdrConversion_.start(source, destination, extension, bitrate);
}

void Settings::next() {
  const auto selection = uke_qt_settings_reads_next(reads_.get());
  if (selection.source == UkeQtSettingsReadRunning) return;
  if (selection.source == UkeQtSettingsReadIdle) { emit changed(); return; }
  const auto id = QString::fromUtf8(selection.id);
  emit changed();
  if (currentRead() != id) return;
  if (id == "battery.protocol") pdSourceAtRead_ = wiredChargingSource_;
  try {
    if (selection.source == UkeQtSettingsReadRefused)
      throw std::runtime_error("This observation requires explicit options or terminal access");
    if (fixture_.enabled) {
      simulated_.start(fixture_.delay(id.toStdString()));
      return;
    }
    if (selection.source == UkeQtSettingsReadKernel) {
      readKernel(id.mid(7));
      return;
    }
    query_ = std::make_unique<Query>(id.toStdString());
    query_->watch(this, [this](const Result &result) {
      query_.reset();
      finish(result);
    });
  } catch (const std::exception &error) {
    Result result;
    result.action_id = id.toStdString();
    result.exit_status = 69;
    result.error = error.what();
    finish(result);
  }
}
void Settings::finish(const Result &r) {
  if (!uke_qt_settings_reads_finish(reads_.get(), r.action_id.c_str())) return;
  const auto id = QString::fromStdString(r.action_id);
  const std::unique_ptr<char, decltype(&uke_qt_text_drop)> accepted(uke_qt_settings_observation(
      r.action_id.c_str(), reinterpret_cast<const std::uint8_t *>(r.output.data()), r.output.size(),
      {r.exit_status, r.running, r.cancelled, r.timed_out, r.truncated}), uke_qt_text_drop);
  if (!accepted) {
    if (id.startsWith("display.plan-rgb"))
      errors_[id]=r.exit_status==64
          ? i18n("The installed Uke Control backend does not provide display mode planning yet.")
          : i18n("The display mode budget could not be read. Check the display connection and try again.");
    else
      errors_[id]=i18n("The provider could not return usable information. Refresh to try again.");
    if (id != "charge.night-status")
      notice_=errors_.value(id);
  } else {
    const auto d = QJsonDocument::fromJson(QByteArray(accepted.get())).object();
    if (id == "battery.protocol") pdContractSource_ = pdSourceAtRead_;
    if (id == "kernel.charging-observations")
      pumpObservationSource_ = d.value("wired_source").toString();
    data_[id]=d;errors_.remove(id);updated_=QDateTime::currentDateTime().toString(QLocale().timeFormat(QLocale::ShortFormat));stamps_[id]=updated_;
    if (id.startsWith("display.plan-rgb") && d.value("schema") == "org.uke.control.display.plan.v1") {
      displayPlanConnectors_.clear();
      for (const auto &card : d.value("cards").toArray()) {
        for (const auto &entry : card.toObject().value("outputs").toArray()) {
          const auto output = entry.toObject();
          const auto connector = output.value("id").toInteger();
          if (connector <= 0) continue;
          const auto name = output.value("kind") == "DSI" ? i18n("Built-in display") : i18n("External display");
          displayPlanConnectors_.append(QVariantMap{{"id", connector}, {"name", i18n("%1 · connector %2", name, connector)}});
        }
      }
    }
    if (id == "overview.storage") {
      const auto inventory = QJsonDocument(component(d).value("blockdevices").toArray()).toJson(QJsonDocument::Compact);
      const std::unique_ptr<char, decltype(&uke_qt_text_drop)> result(uke_qt_linux_partitions(
          reinterpret_cast<const std::uint8_t *>(inventory.constData()), inventory.size()), uke_qt_text_drop);
      const auto partitions = result ? QJsonDocument::fromJson(QByteArray(result.get())).array() : QJsonArray{};
      const QMap<QString, QString> titles{
          {"root", i18n("Running Linux system")}, {"linux", i18n("Linux root volume")},
          {"linux2", i18n("Second Linux volume")}, {"linux_boot", i18n("Linux boot volume")},
          {"linux_swap", i18n("Linux swap")}, {"esp", i18n("EFI system partition")},
          {"boot_a", i18n("Boot slot A")}, {"boot_b", i18n("Boot slot B")},
      };
      storagePartitions_.clear();
      for (const auto &entry : partitions) {
        const auto part = entry.toObject();
        const auto size = part.value("size").toDouble();
        const bool encrypted = part.value("encrypted").toBool();
        storagePartitions_ << QVariantMap{
            {"title", titles.value(part.value("role").toString())},
            {"device", part.value("device").toString()},
            {"filesystem", encrypted ? QStringLiteral("LUKS") : safe(part.value("filesystem").toString().left(24).toStdString())},
            {"size", size > 0 && std::isfinite(size) ? bytes(size) : QString()},
            {"root", part.value("root").toBool()}, {"encrypted", encrypted},
        };
      }
    }
  }
  if (id=="desktop.plasma" && topic_ && topic_->id=="display") readDisplayProfile();
  if (id=="hardware.status") emit deviceInformationChanged();
  emit changed();
  QTimer::singleShot(0,this,&Settings::next);
}
void Settings::readKernel(const QString &kind) {
  const auto argument = kind.toUtf8();
  const auto id = currentRead().toStdString();
  kernelRead_.reset(uke_qt_kernel_read_start(
      reinterpret_cast<const std::uint8_t *>(argument.constData()), argument.size()));
  if (!kernelRead_) {
    Result result;
    result.action_id = id;
    result.exit_status = 69;
    finish(result);
    return;
  }
  kernelNotifier_ = std::make_unique<QSocketNotifier>(
      uke_qt_kernel_read_fd(kernelRead_.get()), QSocketNotifier::Read, this);
  connect(kernelNotifier_.get(), &QSocketNotifier::activated, this, [this, id] {
    const auto observation = uke_qt_kernel_read_take(kernelRead_.get());
    if (!observation.ready)
      return;
    const std::unique_ptr<UkeQtKernelReply, decltype(&uke_qt_kernel_reply_drop)> reply(
        observation.reply, uke_qt_kernel_reply_drop);
    auto *notifier = kernelNotifier_.release();
    notifier->setEnabled(false);
    notifier->disconnect(this);
    notifier->deleteLater();
    kernelRead_.reset();
    Result result;
    result.action_id = id;
    result.exit_status = observation.status;
    result.truncated = observation.truncated;
    result.timed_out = observation.timedOut;
    if (observation.length)
      result.output.assign(reinterpret_cast<const char *>(observation.data), observation.length);
    finish(result);
  });
}
QVariantMap Settings::usbPolicy()const {
  const auto d=data_.value("kernel.dock");
  QString currentRole;
  const auto ports=d.value("ports").toArray();
  if(ports.size()==1){const auto match=QRegularExpression("\\[([^]]+)\\]").match(ports.first().toObject().value("data_role").toString());if(match.hasMatch())currentRole=match.captured(1);}
  return {{"known",data_.contains("kernel.dock")&&!errors_.contains("kernel.dock")},
          {"role",currentRole},
          {"automatic",d.value("kernel_managed").toBool()},
          {"message",i18n("Automatic connection handling belongs to the kernel Type-C controller. Host and Device request a role for the attached partner; they do not save a forced mode. Reconnecting negotiates the role again.")}};
}
QVariantMap Settings::usbDeveloper() const {
  const auto status = QJsonDocument(data_.value("usb.status")).toJson(QJsonDocument::Compact);
  const auto state = uke_qt_usb_developer_state(
      reinterpret_cast<const std::uint8_t *>(status.constData()), status.size(),
      errors_.contains("usb.status"));
  return {{"available", state.available}, {"readyToStart", state.readyToStart},
          {"busy", usbDeveloperJob_ != nullptr}, {"message", usbDeveloperMessage_},
          {"failed", usbDeveloperFailed_}};
}

void Settings::setUsbDeveloper(bool enabled) {
  if (fixture_.enabled || restricted_ || usbDeveloperJob_ || !topic_ || topic_->id != "usb")
    return;
  const auto state = usbDeveloper();
  if (!state.value("available").toBool() || (enabled && !state.value("readyToStart").toBool()))
    return;

  usbDeveloperJob_.reset(uke_qt_usb_developer_start(enabled));
  usbDeveloperMessage_.clear();
  usbDeveloperFailed_ = false;
  watchSettingJob(usbDeveloperJob_, usbDeveloperNotifier_, [this, enabled](UkeQtSettingOutcome outcome) {
    const bool confirmed = outcome == UkeQtSettingConfirmed;
    usbDeveloperFailed_ = !confirmed;
    if (confirmed)
      usbDeveloperMessage_ = enabled ? i18n("The USB serial port is ready. Open it on the connected computer.")
                                     : i18n("The USB developer connection is off.");
    else if (outcome == UkeQtSettingCancelled)
      usbDeveloperMessage_ = i18n("Administrator approval was cancelled.");
    else
      usbDeveloperMessage_ = i18n("The serial connection could not be changed. Check the USB role and close any active serial session.");
    if (topic_ && topic_->id == "usb")
      refresh();
    emit changed();
  });
  emit changed();
}
QVariantList Settings::choices(const QString &kind)const {
  QVariantList out;
  if(fixture_.enabled)return out;
  if(kind=="interface") {
    for(const auto &iface:QNetworkInterface::allInterfaces())if(!(iface.flags()&QNetworkInterface::IsLoopBack))out<<QVariantMap{{"title",iface.humanReadableName()},{"value",iface.name()}};
  } else if(kind=="usb_device") {
    for(const auto &name:QDir("/sys/bus/usb/devices").entryList(QDir::Dirs|QDir::NoDotAndDotDot))if(QRegularExpression("^[0-9]+-[0-9]+(?:\\.[0-9]+)*$").match(name).hasMatch()) {
      QFile f("/sys/bus/usb/devices/"+name+"/product");QString label=name;if(f.open(QIODevice::ReadOnly))label=QString::fromUtf8(f.read(256)).trimmed()+" ("+name+")";
      out<<QVariantMap{{"title",safe(label.toStdString())},{"value",name}};
    }
  } else if(kind=="input_device") {
    for(const auto &name:QDir("/dev/input").entryList({"event*"},QDir::System|QDir::Files))out<<QVariantMap{{"title",name},{"value","/dev/input/"+name}};
  }
  return out;
}
QString Settings::localPath(const QUrl &url)const {return url.isLocalFile()?url.toLocalFile():url.scheme().isEmpty()&&url.path().startsWith('/')&&url.authority().isEmpty()?QDir::cleanPath(url.path()):QString();}
QVariantMap Settings::storageCopy() const {
  return {{"busy", storageCopyJob_.state() != QProcess::NotRunning}, {"message", storageCopyMessage_}};
}

void Settings::startStorageCopy(const QString &source, const QString &destination, int level) {
  startStorageTransfer(source, destination, level, StorageTransfer::Copy);
}

void Settings::startStorageArchive(const QString &source, const QString &destination, int level) {
  startStorageTransfer(source, destination, level, StorageTransfer::Archive);
}

void Settings::startStorageTransfer(const QString &source, const QString &destination, int level, StorageTransfer transfer) {
  if (restricted_ || fixture_.enabled || !topic_ || topic_->id != "storage" ||
      storageCopyJob_.state() != QProcess::NotRunning)
    return;
  const auto limits = storageIoLimits(level);
  if (!source.startsWith('/') || !destination.startsWith('/') ||
      source.contains(QChar::Null) || destination.contains(QChar::Null) || limits.isEmpty()) {
    storageCopyMessage_ = transfer == StorageTransfer::Archive
        ? i18n("Choose the source folder and a new archive on this device.")
        : i18n("Choose the source file and a new destination on this device.");
    emit storageCopyChanged();
    return;
  }
  storageCopyError_.clear();
  storageCopyMessage_.clear();
  storageCopyCancelled_ = false;
  storageTransfer_ = transfer;
  storageCopyJob_.start(QStringLiteral("/usr/bin/ukectl"),
      QStringList{"io-budget", transfer == StorageTransfer::Archive ? QStringLiteral("archive") : QStringLiteral("copy")}
          + limits + QStringList{"--", source, destination});
}

void Settings::cancelStorageCopy() {
  if (!topic_ || topic_->id != "storage" || storageCopyJob_.state() == QProcess::NotRunning) return;
  // ukectl owns the unnamed output and terminates its archive writer when this process exits.
  storageCopyCancelled_ = true;
  storageCopyJob_.kill();
}

QVariantMap Settings::videoRefresh() const {
  const bool available = !fixture_.enabled && !restricted_ &&
      QGuiApplication::platformName().startsWith(QStringLiteral("wayland")) &&
      !qEnvironmentVariableIsEmpty("WAYLAND_DISPLAY") &&
      QFileInfo(QStringLiteral("/usr/bin/mpv")).isExecutable() &&
      QFileInfo(QStringLiteral("/usr/bin/ukectl")).isExecutable();
  return {{QStringLiteral("available"), available},
          {QStringLiteral("busy"), videoRefreshJob_.state() != QProcess::NotRunning},
          {QStringLiteral("error"), videoRefreshError_}};
}

void Settings::playVideosWithMatchedRefresh(const QList<QUrl> &files) {
  if (!topic_ || topic_->id != "display" || !videoRefresh().value("available").toBool() ||
      videoRefreshJob_.state() != QProcess::NotRunning || files.isEmpty())
    return;

  QStringList paths;
  paths.reserve(files.size());
  for (const QUrl &file : files) {
    const QFileInfo selected(file.toLocalFile());
    if (!file.isLocalFile() || !file.host().isEmpty() || !selected.isFile() || !selected.isReadable()) {
      videoRefreshError_ = i18n("Choose readable video files on this device.");
      emit videoRefreshChanged();
      return;
    }
    paths.append(selected.absoluteFilePath());
  }

  videoRefreshError_.clear();
  videoRefreshJob_.setStandardOutputFile(QProcess::nullDevice());
  videoRefreshJob_.setStandardErrorFile(QProcess::nullDevice());
  // The user manager owns playback so closing Settings cannot interrupt restoration.
  QStringList arguments{QStringLiteral("--user"), QStringLiteral("--wait"), QStringLiteral("--collect"),
       QStringLiteral("--quiet"), QStringLiteral("--service-type=exec"),
       QStringLiteral("--expand-environment=no"),
       QStringLiteral("--description=Uke video refresh matching"),
       QStringLiteral("--unit=uke-content-refresh-playback.service"),
       QStringLiteral("--property=KillMode=mixed"), QStringLiteral("--property=TimeoutStopSec=20s"),
       QStringLiteral("--property=StandardOutput=null"), QStringLiteral("--property=StandardError=null"),
       QStringLiteral("--setenv=WAYLAND_DISPLAY"),
       QStringLiteral("--setenv=DBUS_SESSION_BUS_ADDRESS"),
       QStringLiteral("/usr/bin/ukectl"), QStringLiteral("display"), QStringLiteral("content-refresh"),
       QStringLiteral("--input-grace"), QStringLiteral("3"), QStringLiteral("play")};
  arguments.append(paths);
  videoRefreshJob_.start(QStringLiteral("/usr/bin/systemd-run"), arguments);
}

QVariantList Settings::nativeLinks(int area)const {
  if(fixture_.enabled)return {};
  QVariantList out;
  const QList<QVariantMap> entries{
    {{"id","kcm_powerdevilprofilesconfig"},{"title",i18n("KDE energy saving settings")},{"area",1}},
    {{"id","kcm_screenlocker"},{"title",i18n("KDE screen locking settings")},{"area",2}},
    {{"id","kcm_kscreen"},{"title",i18n("KDE display settings")},{"area",2}},
    {{"id","kcm_pulseaudio"},{"title",i18n("KDE sound settings")},{"area",4}},
    {{"id","kcm_networkmanagement"},{"title",i18n("KDE network settings")},{"area",3}},
    {{"id","kcm_bluetooth"},{"title",i18n("KDE Bluetooth settings")},{"area",3}}};
  const auto plugins = QFile::encodeName(QLibraryInfo::path(QLibraryInfo::PluginsPath));
  for (const auto &entry : entries) {
    if (entry.value("area").toInt() != area)
      continue;
    const auto name = entry.value("id").toString().toUtf8();
    if (uke_qt_native_module_available(reinterpret_cast<const std::uint8_t *>(name.constData()), name.size(), plugins.constData()))
      out << entry;
  }
  return out;
}
bool Settings::openNative(const QString &id) {
  if (fixture_.enabled || restricted_)
    return false;
  const auto plugins = QFile::encodeName(QLibraryInfo::path(QLibraryInfo::PluginsPath));
  const auto name = id.toUtf8();
  return uke_qt_native_module_open(reinterpret_cast<const std::uint8_t *>(name.constData()), name.size(), plugins.constData());
}
} // namespace uq
