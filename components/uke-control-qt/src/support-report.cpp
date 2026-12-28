// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include <KLocalizedString>
#include <QClipboard>
#include <QDateTime>
#include <QDir>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QLocale>
#include <QRegularExpression>
#include <QSaveFile>
#include <QSet>
#include <QtConcurrentRun>

namespace uq {
namespace {
QVariantMap fact(const QString &title, const QString &value) {
  return {{"title", title}, {"value", value}};
}

void addSection(QVariantList &sections, const QString &key, const QString &title,
                const QVariantList &rows) {
  if (!rows.isEmpty()) sections << QVariantMap{{"key", key}, {"title", title}, {"rows", rows}};
}

QString valueText(const QString &field, const QJsonValue &value) {
  // A syntactically harmless string can still be an SSID or a machine ID.
  // Validate each value against the collector's vocabulary before sharing.
  static const QRegularExpression version(
      QRegularExpression::anchoredPattern(R"([0-9]{1,3}(?:\.[0-9]{1,3}){1,2})"));
  static const QRegularExpression release(QRegularExpression::anchoredPattern(
      R"([0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}(?:-[0-9]{1,6}(?:-(?:unstable|senemos(?:-development)?)|\.fc[0-9]{2}\.(?:aarch64|x86_64))?)?)"));
  static const QSet<QString> drivers{"swrast", "softpipe", "llvmpipe", "qualcomm", "intel", "radeonsi",
                                     "nvidia", "nouveau", "panfrost", "lima", "virgl", "vmware"};
  const auto label = value.toString();
  if (field == "kwin_version" || field == "mesa_version") {
    if (version.match(label).hasMatch()) return label;
  } else if (field == "kernel_release") {
    if (release.match(label).hasMatch()) return label;
  } else if (field == "graphics_driver") {
    if (drivers.contains(label)) return label;
  } else if (field == "display_compression_policy") {
    if (label == "off" || label == "on" || label == "auto") return label;
  } else if (field == "software_rendering" || field == "display_stream_compression_active") {
    if (value.isBool()) return value.toBool() ? i18n("Yes") : i18n("No");
  } else {
    const auto number = value.toInteger(-1);
    if (number >= 0) return QLocale().toString(number);
  }
  return i18n("Not reported");
}

QMap<QString, QString> observedFields() {
  return {{"kwin_version", i18n("KWin version")}, {"mesa_version", i18n("Mesa version")},
          {"graphics_driver", i18n("Graphics driver")}, {"software_rendering", i18n("Software rendering")},
          {"type_c_ports", i18n("USB-C ports")}, {"usb_device_entries", i18n("USB devices")},
          {"usb_interface_entries", i18n("USB interfaces")},
          {"usb_network_interfaces", i18n("USB network interfaces")},
          {"usb_network_rx_errors", i18n("USB network receive errors")},
          {"usb_network_tx_errors", i18n("USB network transmit errors")},
          {"connected_external_displays", i18n("Connected external displays")},
          {"display_compression_policy", i18n("Display compression policy")},
          {"display_stream_compression_active", i18n("Display Stream Compression active")}};
}

QString collectorStatus(const QString &value) {
  const QMap<QString, QString> labels{
      {"collected", i18n("Collected")}, {"failed", i18n("Failed")},
      {"unavailable", i18n("Unavailable")}, {"truncated", i18n("Truncated")},
      {"bounded", i18n("Reached collection limit")}, {"not_recorded", i18n("Unrecorded")},
  };
  return labels.value(value, i18n("Unrecorded"));
}

QString componentName(const QJsonValue &value) {
  // Match the fixed component_names() in Uke Control. Never copy arbitrary
  // keys from a locally supplied collection or comparison into the clipboard.
  static const QSet<QString> names{
      "journal-kde", "graphics-stack.json", "ufs-health", "wake.json", "partitions.json",
      "device-status.log", "firmware.json", "hardware.json", "hardware-variant.json",
      "usb-topology.json", "display-profiles.json", "display-compression.json", "display-kms.json",
      "kernel", "kernel-messages", "journal-boot", "journal-previous", "failed-units", "services",
      "processes", "proportional-memory", "gpu-time-before", "resource-sample", "cpu-sample",
      "process-sample", "gpu-time-after", "gpu-frequency", "cpu-frequencies", "cgroup-memory",
      "boot-time", "boot-critical-chain", "boot-history", "unit-overrides", "packages",
      "battery-snapshot", "desktop-interfaces", "battery-control", "battery-admission",
      "battery-protocols", "battery-protection", "mounts", "fstab-verify", "display",
      "proc-meminfo.log", "proc-swaps.log", "proc-vmstat.log", "proc-interrupts.log",
      "proc-softirqs.log", "proc-uptime.log", "proc-loadavg.log", "proc-stat.log",
      "proc-schedstat.log", "proc-diskstats.log", "proc-buddyinfo.log", "proc-pressure-cpu.log",
      "proc-pressure-memory.log", "proc-pressure-io.log", "thp-enabled.log", "thp-defrag.log",
      "thp-shmem_enabled.log"};
  const auto name = value.toString();
  return names.contains(name) ? name : QString{};
}

QVariantList showSections(const QJsonObject &document) {
  const auto collection = document.value("collection").toObject();
  const QLocale locale;
  const auto started = collection.value("started_unix_seconds").toInteger();
  const auto elapsed = collection.value("elapsed_ms").toInteger();
  const auto bytes = collection.value("data_bytes").toInteger(-1);
  const auto components = document.value("component_status").toObject();
  QVariantList summary{
      fact(i18n("Coverage"), document.value("partial").toBool() ? i18n("Partial") : i18n("Complete")),
      fact(i18n("Kernel release"), valueText("kernel_release", collection.value("kernel_release"))),
  };
  if (started > 0) {
    const auto date = QDateTime::fromSecsSinceEpoch(started);
    if (date.isValid()) {
      auto row = fact(i18n("Collected"), locale.toString(date, QLocale::ShortFormat));
      row["localOnly"] = true;
      summary << row;
    }
  }
  const auto journal = collection.value("journal_window").toObject();
  const auto sinceUsec = journal.value("since_unix_usec").toInteger(-1);
  const auto untilUsec = journal.value("until_unix_usec").toInteger(-1);
  if (started > 0 && sinceUsec >= 0 && sinceUsec < untilUsec && untilUsec / 1000000 == started) {
    const auto since = QDateTime::fromMSecsSinceEpoch(sinceUsec / 1000);
    const auto until = QDateTime::fromMSecsSinceEpoch(untilUsec / 1000);
    if (since.isValid() && until.isValid()) {
      auto start = fact(i18n("Journal start"), locale.toString(since, QLocale::LongFormat));
      auto end = fact(i18n("Journal end"), locale.toString(until, QLocale::LongFormat));
      start["shared"] = i18n("%1 ms", locale.toString((sinceUsec - untilUsec) / 1000));
      end["shared"] = i18n("%1 ms", locale.toString(0));
      summary << start << end;
    }
  }
  if (elapsed > 0) summary << fact(i18n("Collection time"), i18n("%1 ms", locale.toString(elapsed)));
  if (bytes >= 0) summary << fact(i18n("Report data"), locale.formattedDataSize(bytes));
  if (components.isEmpty()) summary << fact(i18n("Collection outcomes"), i18n("Not recorded"));

  QVariantList observations, outcomes, sections;
  int recorded = 0;
  const auto reported = document.value("observed").toObject();
  const auto fields = observedFields();
  for (auto it = fields.begin(); it != fields.end(); ++it)
    observations << fact(it.value(), valueText(it.key(), reported.value(it.key())));
  for (auto it = components.begin(); it != components.end(); ++it) {
    const auto name = componentName(it.key());
    const auto status = it.value().toString();
    if (name.isEmpty()) continue;
    if (status != "not_recorded") ++recorded;
    if (status != "collected") outcomes << fact(name, collectorStatus(status));
  }
  if (!components.isEmpty())
    summary << fact(i18n("Recorded components"), locale.toString(recorded));
  addSection(sections, "report-summary", i18n("Report summary"), summary);
  addSection(sections, "report-outcomes", i18n("Collection exceptions"), outcomes);
  addSection(sections, "report-hardware", i18n("Hardware and graphics"), observations);
  return sections;
}

QVariantList compareSections(const QJsonObject &document) {
  const auto comparison = document.value("collection_comparison").toObject();
  const auto fields = observedFields();
  const auto changeText = [](const QString &before, const QString &after) {
    return i18nc("before and after report", "%1 → %2", before, after);
  };
  QVariantList changedFields, missingFields, changedOutcomes, missingOutcomes, issues, sections;
  const auto fieldRows = [&](const QString &key, QVariantList &rows) {
    for (const auto &entry : document.value(key).toArray()) {
      const auto change = entry.toObject();
      const auto field = change.value("field").toString();
      const auto label = fields.value(field);
      if (!label.isEmpty()) rows << fact(label, changeText(valueText(field, change.value("before")),
                                                           valueText(field, change.value("after"))));
    }
  };
  fieldRows("changes", changedFields);
  fieldRows("unavailable_fields", missingFields);
  const auto outcomeRows = [&](const QString &key, QVariantList &rows) {
    for (const auto &entry : comparison.value(key).toArray()) {
      const auto outcome = entry.toObject();
      const auto name = componentName(outcome.value("component"));
      if (!name.isEmpty()) rows << fact(name, changeText(collectorStatus(outcome.value("before").toString()),
                                                         collectorStatus(outcome.value("after").toString())));
    }
  };
  outcomeRows("changes", changedOutcomes);
  outcomeRows("missing_outcomes", missingOutcomes);
  for (const auto &entry : comparison.value("persistent_issues").toArray()) {
    const auto issue = entry.toObject();
    const auto name = componentName(issue.value("component"));
    if (!name.isEmpty()) issues << fact(name, collectorStatus(issue.value("status").toString()));
  }
  const auto coverage = [&](const QString &key) {
    return document.value(key).toBool() ? i18n("Partial") : i18n("Complete");
  };
  const QLocale locale;
  QVariantList summary{
      fact(i18n("Earlier report"), coverage("before_partial")),
      fact(i18n("Later report"), coverage("after_partial")),
      fact(i18n("Changed hardware fields"), locale.toString(changedFields.size())),
  };
  if (comparison.value("before_log_available").toBool() && comparison.value("after_log_available").toBool())
    summary << fact(i18n("Changed collection outcomes"), locale.toString(changedOutcomes.size()));
  else
    summary << fact(i18n("Collection outcomes"), i18n("Records missing from one or both reports"));
  const auto ufs = document.value("ufs").toObject();
  if (!ufs.isEmpty()) {
    summary << fact(i18n("UFS health snapshots"),
                    ufs.value("status").toString() == "comparable" ? i18n("Comparable") : i18n("Unavailable"));
  }
  addSection(sections, "comparison-summary", i18n("Comparison summary"), summary);
  addSection(sections, "comparison-collector-changes", i18n("Collection changes"), changedOutcomes);
  addSection(sections, "comparison-collector-issues", i18n("Persistent collection issues"), issues);
  addSection(sections, "comparison-hardware-changes", i18n("Hardware changes"), changedFields);
  addSection(sections, "comparison-collector-missing", i18n("Unrecorded collection outcomes"), missingOutcomes);
  addSection(sections, "comparison-hardware-missing", i18n("Unavailable hardware fields"), missingFields);
  return sections;
}

QVariantMap reportView(const QByteArray &bytes, bool comparing) {
  const QVariantMap failure{{"message", i18n("The selected folder could not be read as a completed local report.")}};
  if (bytes.size() > 262144) return failure;
  const auto document = QJsonDocument::fromJson(bytes).object();
  const auto schema = document.value("schema").toString();
  if (comparing && schema == "org.uke.control.report.compare.v1" &&
      document.value("before_partial").isBool() && document.value("after_partial").isBool() &&
      document.value("changes").isArray())
    return {{"sections", compareSections(document)}};
  if (!comparing && schema == "org.uke.control.report.show.v1" &&
      document.value("partial").isBool() && document.value("collection").isObject())
    return {{"sections", showSections(document)}};
  return failure;
}
}

QString Settings::localReportSummary() const {
  if (!topic_ || topic_->id != "support" || localReport_.value("busy").toBool()) return {};
  const auto sections = localReport_.value("sections").toList();
  QStringList text;
  for (const auto &sectionValue : sections) {
    const auto section = sectionValue.toMap();
    QStringList lines{section.value("title").toString()};
    const auto rows = section.value("rows").toList();
    for (const auto &rowValue : rows) {
      const auto row = rowValue.toMap();
      if (row.value("localOnly").toBool()) continue;
      lines << i18nc("diagnostic label and value on a line of copied text", "%1 — %2",
                     row.value("title").toString(), row.value("shared", row.value("value")).toString());
    }
    text << lines.join(QLatin1Char('\n'));
  }
  return text.join(QStringLiteral("\n\n"));
}

bool Settings::copyLocalReportSummary() const {
  auto *clipboard = QGuiApplication::clipboard();
  const auto text = localReportSummary();
  if (!clipboard || text.isEmpty()) return false;
  clipboard->setText(text, QClipboard::Clipboard);
  return true;
}

bool Settings::saveLocalReportSummary(const QUrl &url) const {
  const auto path = url.toLocalFile();
  if (!url.isLocalFile() || !url.host().isEmpty() || !QDir::isAbsolutePath(path) || path.contains(QChar::Null))
    return false;
  const auto text = localReportSummary();
  if (text.isEmpty()) return false;

  const auto bytes = (text + QLatin1Char('\n')).toUtf8();
  QSaveFile file(path);
  return file.open(QIODevice::WriteOnly)
      && file.setPermissions(QFileDevice::ReadOwner | QFileDevice::WriteOwner)
      && file.write(bytes) == bytes.size() && file.commit();
}

void Settings::inspectLocalReport(const QString &report, const QString &later) {
  if (!topic_ || topic_->id != "support" || localReport_.value("busy").toBool()) return;
  const bool comparing = !later.isEmpty();
  if (!report.startsWith('/') || report.contains(QChar::Null) ||
      (comparing && (!later.startsWith('/') || later.contains(QChar::Null)))) {
    localReport_ = {{"message", i18n("Choose a local report folder.")}};
    emit localReportChanged();
    return;
  }
  if (fixture_.enabled) {
    const auto result = fixture_.result(comparing ? "report.local.compare" : "report.local.show");
    localReport_ = reportView(result.exit_status == 0 ? QByteArray::fromStdString(result.output) : QByteArray{},
                              comparing);
    emit localReportChanged();
    return;
  }
  const QStringList command = comparing ? QStringList{"report", "compare", report, later, "--json"}
                                        : QStringList{"report", "show", report, "--json"};
  connect(&localReportRead_, &QFutureWatcher<QVariantMap>::finished, this, [this] {
    localReport_ = localReportRead_.result();
    emit localReportChanged();
  }, Qt::SingleShotConnection);
  localReport_ = {{"busy", true}};
  localReportRead_.setFuture(QtConcurrent::run([command, comparing] {
    return reportView(readDiagnosticResult(command), comparing);
  }));
  emit localReportChanged();
}
}
