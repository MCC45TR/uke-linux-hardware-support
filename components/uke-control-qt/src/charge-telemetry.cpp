// SPDX-License-Identifier: MIT
#include "charge-telemetry.hpp"
#include "native.hpp"
#include <KLocalizedString>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonArray>
#include <QLocale>
#include <QSocketNotifier>
#include <memory>

namespace uq {
namespace {
QVariantMap formatChargeState(const char *response) {
  const auto report = QJsonDocument::fromJson(QByteArray(response)).object();
  const auto state = report.value("state").toString();
  if (state == "disconnected_during_sample") {
    return {{"connected",false},{"message",i18n("Power adapter disconnected.")}};
  }
  static const QMap<QString,KLocalizedString> states{
    {"adsp_crashed",ki18n("The ADSP crashed. Charging readings are unavailable.")},
    {"adsp_offline",ki18n("The ADSP is offline. Charging readings are unavailable.")},
    {"full",ki18n("The battery is full.")},
    {"charging",ki18n("The battery is charging.")},
    {"connected_not_charging",ki18n("External power is connected. The battery is not charging.")},
    {"connected_unknown",ki18n("External power is connected. The battery driver has not reported a charging state.")},
    {"source_unavailable",ki18n("Charging readings are unavailable.")},
    {"source_changed_during_sample",ki18n("The power connection changed. Updating the readings.")},
    {"disconnected",ki18n("No power adapter is connected. The device is not charging.")}
  };
  auto message = states.value(state,ki18n("The charging driver could not report whether a power adapter is connected.")).toString();
  if (report.value("incomplete_input").toBool()) {
    message += ' ' + i18n("The adapter did not provide a complete voltage and current reading.");
  }
  static const QMap<QString,KLocalizedString> labels{
    {"input_power",ki18n("Adapter input power")},{"input_voltage",ki18n("Input voltage")},{"input_current",ki18n("Input current")},
    {"input_current_limit",ki18n("Input current limit")},{"adapter_current_limit",ki18n("Adapter current limit")},
    {"adapter_voltage_limit",ki18n("Adapter voltage limit")},{"battery_power",ki18n("Battery power")},
    {"battery_voltage",ki18n("Battery voltage")},{"battery_current",ki18n("Battery current")},
    {"technology",ki18n("Charging technology")},{"stage",ki18n("Charge stage")}
  };
  static const QMap<QString,KLocalizedString> protocols{
    {"SDP",ki18n("Standard USB port")},{"CDP",ki18n("USB charging port")},{"DCP",ki18n("Dedicated USB charger")},
    {"C",ki18n("USB Type-C")},{"PD",ki18n("USB Power Delivery")},{"PD_DRP",ki18n("USB Power Delivery (dual-role)")},
    {"PD_PPS",ki18n("USB Power Delivery PPS")},{"ACA",ki18n("USB accessory charger")},{"wireless",ki18n("Wireless charging")}
  };
  static const QMap<QString,KLocalizedString> stages{
    {"Fast",ki18n("Fast charging")},{"Trickle",ki18n("Trickle charging")},{"Standard",ki18n("Standard charging")}
  };
  QVariantList rows;
  const auto readings = report.value("rows").toArray();
  for (const auto &reading : readings) {
    const auto row = reading.toObject();
    const auto id = row.value("id").toString();
    const auto value = row.value("value");
    QString display;
    if (id == "stage") display = stages.value(value.toString()).toString();
    else if (id == "technology") display = protocols.value(value.toString(),ki18n("The adapter has not reported a charging technology.")).toString();
    else display = QLocale().toString(value.toDouble(),'f',2) + ' ' + row.value("unit").toString();
    rows << QVariantMap{{"title",labels.value(id).toString()},{"value",display}};
  }
  return {{"connected",report.value("connected").toBool()},{"wired",report.value("wired").toBool()},
          {"wiredSource",report.value("wired_source").toString()},
          {"retry",report.value("retry").toBool()},{"message",message},{"rows",rows}};
}
}

ChargeTelemetry::ChargeTelemetry(QObject *parent) : QObject(parent) {}

ChargeTelemetry::~ChargeTelemetry() = default;

void ChargeTelemetry::setActive(bool active) {
  if (active == bool(task_))
    return;
  if (!active) {
    if (auto *notifier = events_.release()) {
      notifier->setEnabled(false);
      notifier->disconnect(this);
      notifier->deleteLater();
    }
    task_.reset();
    if (!state_.isEmpty()) {
      state_.clear();
      emit changed();
    }
    return;
  }
  task_.reset(uke_qt_charge_telemetry_start(state_.value("connected").toBool()));
  if (!task_)
    return;
  events_ = std::make_unique<QSocketNotifier>(uke_qt_charge_telemetry_fd(task_.get()), QSocketNotifier::Read, this);
  connect(events_.get(), &QSocketNotifier::activated, this, [this] {
    const std::unique_ptr<char, decltype(&uke_qt_text_drop)> response(
        uke_qt_charge_telemetry_take(task_.get()), uke_qt_text_drop);
    if (!response)
      return;
    const auto next = formatChargeState(response.get());
    if (next != state_) {
      state_ = next;
      emit changed();
    }
  });
}
} // namespace uq
