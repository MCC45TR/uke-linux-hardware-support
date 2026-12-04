// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include "native.hpp"
#include <KLocalizedString>
#include <memory>
#include <vector>
namespace uq {
namespace {
QVariantMap historyUnavailable(const QString &message) {
  return {{"busy", false}, {"available", false}, {"message", message}};
}

QVariantMap historyReport(const char *document) {
  if (!document)
    return historyUnavailable(i18n("Invalid history response"));
  auto report = QJsonDocument::fromJson(QByteArray(document)).object().toVariantMap();
  report["message"] = report.value("available").toBool()
      ? i18n("Recorded battery percentage. Gaps are not measurements.") : i18n("Not enough valid history yet");
  return report;
}
}
QVariantMap normaliseHistory(const QVariantList &input,qint64 start,qint64 end) {
  if (input.size() > 4096) return historyReport(nullptr);
  std::vector<UkeQtHistoryReading> records;
  records.reserve(input.size());
  for (const auto &entry : input) {
    const auto row = entry.toList();
    if (row.size() != 3) continue;
    bool timeOk = false, percentOk = false, stateOk = false;
    const auto time = row[0].toLongLong(&timeOk);
    const auto percent = row[1].toDouble(&percentOk);
    const auto state = row[2].toUInt(&stateOk);
    if (timeOk && percentOk && stateOk) records.push_back({time, percent, state});
  }
  const std::unique_ptr<char, decltype(&uke_qt_text_drop)> parsed(
      uke_qt_battery_history(records.data(), records.size(), start, end), uke_qt_text_drop);
  return historyReport(parsed.get());
}
void Settings::stopHistoryRead() {
  if (auto *notifier = historyNotifier_.release()) {
    notifier->setEnabled(false);
    notifier->disconnect(this);
    notifier->deleteLater();
  }
  historyRead_.reset();
}
void Settings::loadHistory(unsigned seconds) {
  if(!topic_||topic_->id!="charging"||(seconds!=3600&&seconds!=86400))return;
  stopHistoryRead();
  history_={{"busy",true},{"available",false},{"message",i18n("Reading existing battery history…")}};
  if(fixture_.enabled) {
    // Fixture data can never fall through to the real system bus.
    const auto data=fixture_.results.value("battery.status").toObject().value("data").toObject();
    auto records=data.value("history").toArray().toVariantList();
    const auto fixtureEnd=data.value("history_end").toInteger(QDateTime::currentSecsSinceEpoch());
    history_=normaliseHistory(records,fixtureEnd-seconds,fixtureEnd);emit historyChanged();return;
  }
  historyRead_.reset(uke_qt_battery_history_start(seconds));
  if (!historyRead_) {
    history_ = historyUnavailable(i18n("Battery history is unavailable from UPower"));
    emit historyChanged();
    return;
  }
  historyNotifier_ = std::make_unique<QSocketNotifier>(uke_qt_battery_history_fd(historyRead_.get()), QSocketNotifier::Read, this);
  connect(historyNotifier_.get(), &QSocketNotifier::activated, this, [this] {
    const auto reply = uke_qt_battery_history_take(historyRead_.get());
    if (reply.status == UkeQtBatteryHistoryPending)
      return;
    const std::unique_ptr<char, decltype(&uke_qt_text_drop)> report(reply.report, uke_qt_text_drop);
    stopHistoryRead();
    switch (reply.status) {
    case UkeQtBatteryHistoryReport:
      history_ = historyReport(report.get());
      break;
    case UkeQtBatteryHistoryMultiple:
      history_ = historyUnavailable(i18n("Multiple battery histories found; no source was guessed"));
      break;
    case UkeQtBatteryHistoryMissing:
      history_ = historyUnavailable(i18n("The battery provider has no recorded history"));
      break;
    case UkeQtBatteryHistoryUnavailable:
      history_ = historyUnavailable(i18n("Battery history is unavailable from UPower"));
      break;
    default:
      history_ = historyReport(nullptr);
      break;
    }
    emit historyChanged();
  });
  emit historyChanged();
}
} // namespace uq
