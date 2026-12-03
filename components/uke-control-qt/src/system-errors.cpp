// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include "native.hpp"

#include <KLocalizedString>
#include <QDateTime>
#include <QtConcurrentRun>
#include <memory>

namespace uq {
namespace {
QVariantMap scanJournal(const QVariantList &previous, int olderBoot) {
  const auto request = QJsonDocument(QJsonArray::fromVariantList(previous)).toJson(QJsonDocument::Compact);
  const std::unique_ptr<char, decltype(&uke_qt_text_drop)> response(
      uke_qt_scan_system_errors(reinterpret_cast<const std::uint8_t *>(request.constData()), request.size(), olderBoot),
      uke_qt_text_drop);
  if (!response) {
    return {{"message", i18n("The scan was incomplete. Some journal entries could not be read.")}};
  }
  auto result = QJsonDocument::fromJson(QByteArray(response.get())).toVariant().toMap();
  const auto notice = result.take("notice").toString();
  if (notice == "unreadable") {
    return {{"message", i18n("No system journal was readable. Check this account’s journal access.")}};
  }
  auto groups = result.value("boots").toList();
  for (auto &entry : groups) {
    auto boot = entry.toMap();
    const auto index = boot.value("index").toInt();
    boot["title"] = index == 0 ? i18n("Current boot") : i18n("Boot %1", index);
    boot["date"] = QDateTime::fromMSecsSinceEpoch(boot.value("start_ms").toLongLong()).toString("yyyy-MM-dd HH:mm");
    if (boot.contains("rows")) {
      auto rows = boot.value("rows").toList();
      for (auto &item : rows) {
        auto row = item.toMap();
        const auto time = QDateTime::fromMSecsSinceEpoch(row.value("time_ms").toLongLong());
        row["time"] = time.toString("yyyy-MM-dd HH:mm:ss");
        if (row.value("message").toString().isEmpty()) {
          row["message"] = i18n("Message unavailable in the journal");
        }
        item = row;
      }
      boot["rows"] = rows;
    }
    entry = boot;
  }
  result["boots"] = groups;
  result["message"] = notice == "incomplete" ? i18n("The scan was incomplete. Some journal entries could not be read.") : QString();
  return result;
}
}

void Settings::scanSystemErrors(int olderBoot) {
  if (!topic_ || topic_->id != "system-errors" || systemErrorsScan_.isRunning()) return;
  const auto previous=systemErrors_.value("boots").toList();
  if (olderBoot < -1 || olderBoot>=previous.size()) return;
  if (fixture_.enabled) {
    const QVariantList rows{QVariantMap{{"message", "Atomic commit returned EBUSY"},
        {"source", "kernel"}, {"time", "2026-11-28 09:00:01"}, {"level", "message"}}};
    systemErrors_ = {{"boots", QVariantList{QVariantMap{{"title", i18n("Current boot")}, {"date", "2026-11-28 09:00"},
        {"rows", rows}, {"limited", false}}}}, {"message", QString()}};
    emit systemErrorsChanged();
    return;
  }
  connect(&systemErrorsScan_, &QFutureWatcher<QVariantMap>::finished, this, [this] {
    systemErrors_ = systemErrorsScan_.result();
    emit systemErrorsChanged();
  }, Qt::SingleShotConnection);
  systemErrors_["busy"] = true;
  systemErrorsScan_.setFuture(QtConcurrent::run(scanJournal,previous,olderBoot));
  emit systemErrorsChanged();
}
} // namespace uq
