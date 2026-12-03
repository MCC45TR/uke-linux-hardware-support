// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include "native.hpp"
#include <KLocalizedString>
#include <QJsonDocument>
#include <QLocale>
#include <memory>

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
