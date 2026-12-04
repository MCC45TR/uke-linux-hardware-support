// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include "native.hpp"
#include <KLocalizedString>
#include <QDir>
#include <QFileInfo>
#include <QJsonDocument>
#include <QLocale>
#include <QProcess>
#include <QRegularExpression>
#include <QtConcurrentRun>
#include <algorithm>
#include <memory>
#include <utility>

namespace uq {
namespace {
using NativeText = std::unique_ptr<char, decltype(&uke_qt_text_drop)>;

QVariantMap fact(const QString &label, const QString &value) {
  return {{"title", label}, {"value", value.isEmpty() ? i18n("Not reported") : value}};
}
}

namespace {
QString ufsLifetime(const QJsonValue &value) {
  if (value.isNull() || value.isUndefined()) return {};
  const auto code=value.toInt();
  if (code==11) return i18n("Estimated lifetime exceeded");
  if (code<1 || code>10) return {};
  return i18n("%1–%2% of estimated lifetime used",(code-1)*10,code*10);
}
QString ufsPreEol(const QJsonValue &value) {
  switch (value.toInt()) {
  case 1: return i18n("Normal");
  case 2: return i18n("Reserved block use warning");
  case 3: return i18n("Critical reserved block use");
  default: return {};
  }
}
void addUfsHealth(QVariantList &facts,const QJsonObject &health) {
  facts<<fact(i18n("Lifetime estimate A"),ufsLifetime(health.value("life_time_a")))
       <<fact(i18n("Lifetime estimate B"),ufsLifetime(health.value("life_time_b")))
       <<fact(i18n("Pre-end-of-life status"),ufsPreEol(health.value("pre_eol")));
  const auto writeBooster=health.value("write_booster_enabled");
  facts<<fact(i18n("WriteBooster"),!writeBooster.isBool()?QString{}:
            writeBooster.toBool()?i18n("Enabled"):i18n("Disabled"))
       <<fact(i18n("WriteBooster lifetime"),ufsLifetime(health.value("write_booster_life_time")));
  const auto appendCount=[&](const QString &label,const QJsonValue &value) {
    const auto count=value.toInteger(-1);
    facts<<fact(label,count<0?QString{}:QLocale().toString(count));
  };
  const auto freeTenths=health.value("write_booster_free_tenths").toInt(-1);
  facts<<fact(i18n("WriteBooster buffer available"),freeTenths<0?QString{}:i18n("%1%",freeTenths*10));
  appendCount(i18n("Critical health events since boot"),health.value("critical_health_events"));
  appendCount(i18n("UFS link errors since boot"),health.value("uic_link_errors"));
  const auto errors=health.value("scsi_io_errors").toObject();
  for (auto disk=errors.begin(); disk!=errors.end(); ++disk)
    appendCount(i18n("SCSI I/O errors (%1)",disk.key()),disk.value());
}

void addUfsLogicalUnits(QVariantList &facts, const QJsonArray &units, const QLocale &locale) {
  if (units.isEmpty()) return;
  facts << fact(i18n("UFS logical units"), locale.toString(units.size()));
  for (const auto &entry : units) {
    const auto unit = entry.toObject();
    const auto name = unit.value("name").toString();
    if (name.isEmpty()) continue;
    const auto capacity = unit.value("capacity_bytes").toInteger();
    const auto blockSize = unit.value("logical_block_bytes").toInteger();
    const auto capacityText = capacity > 0 ? locale.formattedDataSize(capacity)
                                           : i18n("Capacity unavailable");
    const auto blockText = blockSize > 0
        ? i18n("%1-byte logical blocks", locale.toString(blockSize))
        : i18n("Logical block size unavailable");
    facts << fact(i18n("Logical unit %1", name), i18n("%1 · %2", capacityText, blockText));
  }
}

QVariantMap ufsSampleError() {
  return {{"message", i18n("UFS counters could not be sampled.")}};
}

QVariantMap ufsSampleReport(const QByteArray &bytes) {
  if (bytes.size() > 65536) return ufsSampleError();
  const auto sample = QJsonDocument::fromJson(bytes).object();
  const auto elapsed = sample.value("elapsed_ms").toInteger();
  const auto controllers = sample.value("controllers").toArray();
  if (sample.value("schema").toString() != "org.uke.control.hardware.ufs-events.sample.v1"
      || !sample.value("read_only").toBool() || elapsed <= 0 || controllers.size() > 16) {
    return ufsSampleError();
  }
  if (controllers.isEmpty()) {
    return {{"message", i18n("No UFS controller reported error counters.")}};
  }
  const QList<std::pair<QString, QString>> counters = {
      {"phy_adapter", i18n("PHY adapter errors")},
      {"data_link", i18n("Data-link errors")},
      {"network", i18n("Network-layer errors")},
      {"transport", i18n("Transport errors")},
      {"dme", i18n("DME errors")},
      {"auto_hibernate", i18n("Automatic hibernate errors")},
      {"fatal", i18n("Fatal errors")},
      {"link_startup", i18n("Link startup errors")},
      {"resume", i18n("Resume errors")},
      {"suspend", i18n("Suspend errors")},
      {"logical_unit_resets", i18n("Logical unit resets")},
      {"host_resets", i18n("Host resets")},
      {"scsi_command_aborts", i18n("SCSI command aborts")},
      {"critical_health_events", i18n("Critical health events")},
      {"uic_link_error_count", i18n("UIC link errors")},
  };
  QVariantList results;
  const QLocale locale;
  for (const auto &entry : controllers) {
    const auto controller = entry.toObject();
    const auto deltas = controller.value("delta_events").toObject();
    const auto unavailable = controller.value("unavailable_counters").toArray();
    const auto decreased = controller.value("decreased_counters").toArray();
    if (!controller.value("delta_events").isObject()
        || !controller.value("unavailable_counters").isArray()
        || !controller.value("decreased_counters").isArray()) return ufsSampleError();
    QVariantList rows;
    int reported = 0;
    int missing = 0;
    for (const auto &[key, label] : counters) {
      const auto count = deltas.value(key).toInteger(-1);
      if (unavailable.contains(key)) {
        ++missing;
      } else if (decreased.contains(key)) {
        ++reported;
        rows << fact(label, i18n("Counter reset or decreased"));
      } else if (count >= 0) {
        ++reported;
        rows << fact(label, locale.toString(count));
      } else {
        ++missing;
      }
    }
    results << QVariantMap{
        {"title", controllers.size() > 1 ? i18n("Storage controller %1", results.size()+1) : QString{}},
        {"summary", i18n("%1 counters reported, %2 unavailable", reported, missing)},
        {"rows", rows},
    };
  }
  return {{"elapsed_ms", elapsed},
          {"duration", i18n("Changes over %1 ms", locale.toString(elapsed))},
          {"controllers", results}};
}

}

QByteArray readDiagnosticResult(const QStringList &arguments) {
  QProcess process;
  process.setStandardErrorFile(QProcess::nullDevice());
  process.start(QStringLiteral("/usr/bin/ukectl"), arguments);
  if (!process.waitForStarted(1000)) return {};
  if (!process.waitForFinished(4500)) {
    process.kill();
    process.waitForFinished(500);
    return {};
  }
  if (process.exitStatus() != QProcess::NormalExit || process.exitCode() != 0) return {};
  return process.readAllStandardOutput();
}

namespace {
QVariantMap runtimePowerReport(const QByteArray &bytes, const QString &device) {
  const QVariantMap failed{{"device", device},
                           {"message", i18n("Could not sample the selected device. Try again.")}};
  if (bytes.size() > 16384) return failed;
  const auto report = QJsonDocument::fromJson(bytes).object();
  const auto initial = report.value("state").toObject();
  const auto sample = report.value("sample").toObject();
  const auto final = sample.value("final_state").toObject();
  const auto residency = sample.value("residency").toObject();
  const auto elapsed = sample.value("elapsed_ms").toInteger();
  if (report.value("schema").toString() != "org.uke.control.hardware.runtime-pm.v1"
      || !report.value("read_only").toBool() || report.value("bus").toString() != "platform"
      || report.value("device").toString() != device || elapsed <= 0
      || initial.isEmpty() || final.isEmpty() || residency.isEmpty()) return failed;

  const QMap<QString, QString> states{
      {"active", i18n("Active")}, {"suspended", i18n("Suspended")},
      {"suspending", i18n("Suspending")}, {"resuming", i18n("Resuming")},
      {"unsupported", i18n("Unsupported")}, {"error", i18n("Error")},
  };
  const QMap<QString, QString> policies{
      {"auto", i18n("Automatic")}, {"on", i18n("Always on")},
  };
  const QMap<QString, QString> evidence{
      {"none_observed", i18n("No transition observed")},
      {"endpoints_changed", i18n("State changed during the sample")},
      {"opposite_residency", i18n("The device spent time in both states")},
      {"in_progress", i18n("Transition in progress")},
      {"inconclusive", i18n("Inconclusive")},
  };
  const QLocale locale;
  const auto duration = [&](qint64 ms) { return ms >= 0 ? i18n("%1 ms", locale.toString(ms)) : QString{}; };
  const auto decreased = residency.value("counters_decreased").toBool();
  const auto residencyTime = [&](const QString &key) {
    return decreased ? QString{} : duration(residency.value(key).toInteger(-1));
  };
  return {{"device", device},
          {"message", decreased ? i18n("The time counters decreased during the sample. Try again.") : QString{}},
          {"rows", QVariantList{
               fact(i18n("Sample duration"), duration(elapsed)),
               fact(i18n("Runtime power policy"), policies.value(final.value("control").toString())),
               fact(i18n("Initial state"), states.value(initial.value("runtime_status").toString())),
               fact(i18n("Final state"), states.value(final.value("runtime_status").toString())),
               fact(i18n("Active time"), residencyTime("active_ms")),
               fact(i18n("Suspended time"), residencyTime("suspended_ms")),
               fact(i18n("Transition"), evidence.value(sample.value("transition_evidence").toString())),
          }}};
}
}

void Settings::sampleUfsEvents() {
  if (!topic_ || topic_->id != "storage" || ufsEvents_.value("busy").toBool()) return;
  if (fixture_.enabled) {
    const auto result = fixture_.result("hardware.ufs-events");
    ufsEvents_ = result.exit_status == 0
        ? ufsSampleReport(QByteArray::fromStdString(result.output)) : ufsSampleError();
    emit ufsEventsChanged();
    return;
  }
  connect(&ufsEventsScan_, &QFutureWatcher<QVariantMap>::finished, this, [this] {
    ufsEvents_ = ufsEventsScan_.result();
    emit ufsEventsChanged();
  }, Qt::SingleShotConnection);
  ufsEvents_ = {{"busy", true}};
  ufsEventsScan_.setFuture(QtConcurrent::run([] {
    return ufsSampleReport(readDiagnosticResult({"hardware", "ufs-health", "sample", "1000", "--json"}));
  }));
  emit ufsEventsChanged();
}

QVariantList Settings::runtimePowerTargets() const {
  if (fixture_.enabled) {
    return {
        QVariantMap{{"device", QStringLiteral("example.gpu,0")}, {"title", i18n("Graphics processor")}},
        QVariantMap{{"device", QStringLiteral("example.ufs,0")}, {"title", i18n("Internal UFS storage")}},
    };
  }
  const QList<std::pair<QString, QString>> drivers{
      {"adreno", i18n("Graphics processor")},
      {"ufshcd-qcom", i18n("Internal UFS storage")},
      {"qcom-iris", i18n("Video codec")},
      {"qcom-camss-sm7675", i18n("Camera controller")},
      {"msm_dpu", i18n("Display controller")},
  };
  static const QRegularExpression deviceName(
      QRegularExpression::anchoredPattern(QStringLiteral("[A-Za-z0-9_][A-Za-z0-9.,_:-]{0,119}")));
  QVariantList targets;
  for (const auto &[driver, title] : drivers) {
    const QDir directory(QStringLiteral("/sys/bus/platform/drivers/") + driver);
    const auto entries = directory.entryList(QDir::Dirs | QDir::NoDotAndDotDot);
    QStringList devices;
    for (const auto &device : entries) {
      if (deviceName.match(device).hasMatch()
          && QFileInfo(directory.filePath(device + QStringLiteral("/power/runtime_status"))).isReadable()) {
        devices << device;
      }
    }
    for (const auto &device : devices) {
      targets << QVariantMap{{"device", device},
                             {"title", devices.size() > 1 ? i18n("%1 (%2)", title, device) : title}};
    }
  }
  return targets;
}

void Settings::sampleRuntimePower(const QString &device) {
  if (!topic_ || topic_->id != "diagnostics" || runtimePower_.value("busy").toBool()) return;
  const auto targets = runtimePowerTargets();
  if (std::none_of(targets.cbegin(), targets.cend(), [&](const QVariant &target) {
        return target.toMap().value("device").toString() == device;
      })) return;
  if (fixture_.enabled) {
    const auto result = fixture_.result("hardware.runtime-pm." + device.toStdString());
    runtimePower_ = runtimePowerReport(
        result.exit_status == 0 ? QByteArray::fromStdString(result.output) : QByteArray{}, device);
    emit runtimePowerChanged();
    return;
  }
  connect(&runtimePowerScan_, &QFutureWatcher<QVariantMap>::finished, this, [this] {
    runtimePower_ = runtimePowerScan_.result();
    emit runtimePowerChanged();
  }, Qt::SingleShotConnection);
  runtimePower_ = {{"device", device}, {"busy", true}};
  runtimePowerScan_.setFuture(QtConcurrent::run([device] {
    return runtimePowerReport(
        readDiagnosticResult({"hardware", "runtime-pm", "platform", device, "1000", "--json"}), device);
  }));
  emit runtimePowerChanged();
}

QByteArray platformDeviceInventory() {
  const NativeText inventory(uke_qt_device_inventory(), uke_qt_text_drop);
  return inventory ? QByteArray(inventory.get()) : QByteArray("null");
}

QVariantList Settings::deviceInformation() const {
  const auto status = QJsonDocument(data_.value("hardware.status")).toJson(QJsonDocument::Compact);
  const NativeText model(uke_qt_device_information(deviceBoard_.constData(), status.constData()),
                         uke_qt_text_drop);
  if (!model) return {};
  const auto groups = QJsonDocument::fromJson(QByteArray(model.get())).object().value("groups").toArray();
  if (groups.isEmpty()) return {};
  const QMap<QString, QString> titles{
      {"hardware", i18n("Hardware")}, {"sensors", i18n("Sensors")},
      {"temperature-sensors", i18n("Temperature sensors")}, {"compatible-accessories", i18n("Compatible accessories")},
      {"codename", i18n("Device code name")}, {"chipset", i18n("Chipset")},
      {"board-memory", i18n("Memory in the Device Tree")}, {"manufacturer", i18n("Manufacturer")},
      {"capacity", i18n("Capacity")}};
  const QMap<QString, QString> roles{
      {"processor", i18n("Processor")}, {"ram", i18n("RAM")},
      {"compatible-pen", i18n("Compatible pen")}, {"compatible-keyboard", i18n("Compatible keyboard")},
      {"display-panel", i18n("Display panel")}, {"touch-controller", i18n("Touch controller")},
      {"ufs-storage", i18n("Internal UFS storage")}, {"wifi", i18n("Wi-Fi adapter")},
      {"bluetooth", i18n("Bluetooth adapter")}, {"battery-pack", i18n("Battery pack")},
      {"graphics", i18n("Graphics processor")}, {"usb-audio", i18n("USB-C audio routing")},
      {"backlight-primary", i18n("Primary backlight driver")}, {"backlight-secondary", i18n("Secondary backlight driver")},
      {"speaker-amplifier", i18n("Speaker amplifier")}, {"nfc-tag", i18n("Built-in NFC tag")},
      {"camera-sensor", i18n("Camera sensor")}, {"audio-component", i18n("Audio component")},
      {"video-codec", i18n("Video codec")}, {"camera-device", i18n("Camera device")},
      {"acceleration", i18n("Acceleration")}, {"angular-velocity", i18n("Angular velocity")},
      {"magnetic-field", i18n("Magnetic field")}, {"proximity", i18n("Proximity")},
      {"ambient-light", i18n("Ambient light")}, {"pressure", i18n("Pressure")},
      {"temperature", i18n("Temperature")}, {"gravity", i18n("Gravity")},
      {"orientation", i18n("Orientation")}, {"voltage", i18n("Voltage")},
      {"current", i18n("Current")}, {"ambient-colour", i18n("Ambient colour")},
      {"light-flicker", i18n("Light flicker")}, {"magnetic-heading", i18n("Magnetic heading")},
      {"sensor-reading", i18n("Sensor reading")}};
  const QLocale locale;
  QVariantList result;
  for (const auto &entry : groups) {
    const auto group = entry.toObject();
    QVariantList cards;
    for (const auto &item : group.value("cards").toArray()) {
      const auto card = item.toObject();
      QVariantList rows;
      QStringList functions;
      for (const auto &role : card.value("roles").toArray()) {
        const auto localized = roles.value(role.toString());
        if (!localized.isEmpty() && !functions.contains(localized)) functions << localized;
      }
      if (!functions.isEmpty()) rows << fact(i18n("Function"), locale.createSeparatedList(functions));
      for (const auto &row : card.value("rows").toArray()) {
        const auto fields = row.toObject();
        const auto value = fields.contains("bytes") ? locale.formattedDataSize(fields.value("bytes").toInteger())
                                                   : fields.value("value").toString();
        rows << fact(titles.value(fields.value("title").toString()), value);
      }
      addUfsLogicalUnits(rows, card.value("ufs_logical_units").toArray(), locale);
      const auto ufsHealth = card.value("ufs_health");
      if (ufsHealth.isObject()) addUfsHealth(rows, ufsHealth.toObject());
      cards << QVariantMap{{"key", card.value("key").toString()}, {"title", card.value("title").toString()},
                           {"rows", rows}};
    }
    result << QVariantMap{{"title", titles.value(group.value("title").toString())}, {"cards", cards}};
  }
  return result;
}
}
