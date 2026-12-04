// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include "native.hpp"

#include <KLocalizedString>
#include <QDateTime>
#include <QRegularExpression>
#include <QtConcurrentRun>
#include <memory>

namespace uq {
namespace {
QString kernelEventTitle(const QString &phase) {
  if (phase == "primary_gpt") return i18n("Invalid primary GPT");
  if (phase == "backup_gpt") return i18n("Invalid backup GPT");
  if (phase == "primary_gpt_using_alternate") return i18n("Matching backup GPT used");
  if (phase == "context_fault") return i18n("IOMMU context fault");
  if (phase == "gpi_transfer") return i18n("Camera bus GPI transfer failure");
  if (phase == "transaction_error") return i18n("GPI transaction failure");
  if (phase == "matrix_rejected") return i18n("Touch matrix packet rejected");
  if (phase == "vb2_streamon_warning") return i18n("Video streaming warning");
  if (phase == "entry") return i18n("Suspend entry");
  if (phase == "exit") return i18n("Suspend exit");
  if (phase == "callback_error") return i18n("Suspend callback failure");
  if (phase == "rate_limited") return i18n("Audit events rate limited");
  if (phase == "watchdog_stop") return i18n("Watchdog stop warning");
  if (phase == "ext4_error") return i18n("Ext4 error");
  if (phase == "scsi_io_error") return i18n("SCSI I/O error");
  if (phase == "oom") return i18n("Out of memory");
  return {};
}

QVariantMap bootEventReport(const QJsonObject &response) {
  const auto status = response.value("status").toString();
  if (status == "unavailable") {
    return {{"message", i18n("The installed Uke Control Core does not provide this summary.")}};
  }
  if (status != "ok" || !response.value("boots").isArray()) {
    return {{"message", i18n("The boot event summary could not be read. Check the Core version and this account’s journal access.")}};
  }

  static const QRegularExpression releasePattern(
      QRegularExpression::anchoredPattern(QStringLiteral(R"([0-9]+\.[0-9]+\.[0-9]+[A-Za-z0-9._+-]*)")));
  QMap<int, QVariantMap> byBoot;
  for (const auto &entry : response.value("boots").toArray()) {
    const auto boot = entry.toObject();
    const int index = boot.value("boot_offset").toInt(1);
    if (index > 0 || index < -3 || byBoot.contains(index)) continue;

    QVariantList rows;
    const auto kernelEvents = boot.value("events").toArray();
    constexpr qsizetype maxRows = 64;
    const bool kernelAvailable = boot.value("available").toBool();
    bool clipped = boot.value("clipped").toBool() || boot.value("invalid_entries").toInt() > 0;
    for (const auto &entry : kernelEvents) {
      const auto event = entry.toObject();
      const auto title = kernelEventTitle(event.value("phase").toString());
      const int count = event.value("count").toInt();
      const auto first = event.value("first_usec").toInteger(-1);
      const auto last = event.value("last_usec").toInteger(-1);
      if (title.isEmpty() || count < 1 || first < 0 || last < first) {
        clipped = true;
        continue;
      }
      if (rows.size() >= maxRows) {
        clipped = true;
        break;
      }
      QStringList details{i18np("One occurrence", "%1 occurrences", count),
          first == last ? i18n("%1 µs after boot", first) : i18n("%1–%2 µs after boot", first, last)};
      const auto suppressed = event.value("suppressed").toInteger();
      if (suppressed > 0) details.append(i18n("Suppressed %1", suppressed));
      const auto error = event.value("errno");
      if (error.isDouble()) details.append(i18n("Error number %1", error.toInt()));
      rows.append(QVariantMap{{"title", title}, {"detail", details.join(QStringLiteral(" · "))}});
    }
    const auto kernel = boot.value("kernel").toString();
    byBoot.insert(-index, {{"title", index == 0 ? i18n("Current boot") : i18n("Boot %1", index)},
        {"kernel", kernel.size() <= 96 && releasePattern.match(kernel).hasMatch() ? kernel : QString()},
        {"available", kernelAvailable},
        {"clipped", clipped}, {"rows", rows}});
  }
  QVariantList boots;
  for (const auto &boot : byBoot) boots.append(boot);
  if (boots.isEmpty()) {
    return {{"message", i18n("No retained boot summaries are accessible to this account.")}};
  }
  return {{"boots", boots}};
}

QVariantMap scanBootJournal() {
  const std::unique_ptr<char, decltype(&uke_qt_text_drop)> response(uke_qt_load_boot_events(), uke_qt_text_drop);
  return bootEventReport(response ? QJsonDocument::fromJson(QByteArray(response.get())).object() : QJsonObject{});
}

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

void Settings::scanBootEvents() {
  if (!topic_ || topic_->id != "system-errors" || bootEvents_.value("busy").toBool()) return;
  if (fixture_.enabled) {
    bootEvents_ = bootEventReport(QJsonDocument::fromJson(R"json(
      {"status":"ok","boots":[
        {"boot_offset":-1,"kernel":"0123456789abcdef0123456789abcdef","available":false},
        {"boot_offset":0,"kernel":"7.3.7-8","available":true,"events":[
          {"phase":"backup_gpt","count":2,"first_usec":850123,"last_usec":851363},
          {"phase":"gpi_transfer","count":1,"first_usec":910000,"last_usec":910000,"errno":-5},
          {"phase":"rate_limited","count":1,"first_usec":920000,"last_usec":920000,"suppressed":14},
          {"phase":"private path","count":1,"first_usec":930000,"last_usec":930000}
        ]}
      ]}
      )json").object());
    emit bootEventsChanged();
    return;
  }
  connect(&bootEventsScan_, &QFutureWatcher<QVariantMap>::finished, this, [this] {
    bootEvents_ = bootEventsScan_.result();
    emit bootEventsChanged();
  }, Qt::SingleShotConnection);
  bootEvents_["busy"] = true;
  emit bootEventsChanged();
  bootEventsScan_.setFuture(QtConcurrent::run(scanBootJournal));
}
} // namespace uq
