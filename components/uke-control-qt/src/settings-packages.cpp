// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include "native.hpp"
#include <KLocalizedString>
#include <algorithm>
#include <memory>

namespace uq {
namespace {
QJsonObject packageReport(char *buffer) {
  const std::unique_ptr<char, decltype(&uke_qt_text_drop)> report(buffer, uke_qt_text_drop);
  return report ? QJsonDocument::fromJson(QByteArray(report.get())).object() : QJsonObject{};
}
}
QVariantMap Settings::updateChannel() const {
  const auto input = QJsonDocument(data_.value("channel.status")).toJson(QJsonDocument::Compact);
  auto report = packageReport(uke_qt_update_channel(reinterpret_cast<const std::uint8_t *>(input.constData()),
      input.size(), errors_.contains("channel.status")));
  report["kernel"] = safe(report.value("kernel").toString().left(120).toStdString());
  return report.toVariantMap();
}

void Settings::runPackageOperation(const QString &operation,const QString &channel) {
  if (fixture_.enabled || restricted_ || packageJob_ || !topic_ || topic_->id!="updates" || busy())
    return;
  const auto choices = operation == "channel" ? actionChoices("channel.set", "channel") : QVariantList{};
  const bool offered = std::any_of(choices.cbegin(), choices.cend(), [&](const auto &choice) {
    return choice.toMap().value("value").toString() == channel;
  });
  const auto name = operation.toUtf8(), target = channel.toUtf8();
  const auto report = QJsonDocument(data_.value("channel.status")).toJson(QJsonDocument::Compact);
  const auto launch = uke_qt_package_job_start(
      reinterpret_cast<const std::uint8_t *>(name.constData()), name.size(),
      reinterpret_cast<const std::uint8_t *>(target.constData()), target.size(),
      reinterpret_cast<const std::uint8_t *>(report.constData()), report.size(),
      errors_.contains("channel.status"), offered);
  if (launch.kind == UkeQtPackageRefused)
    return;
  if (!launch.job) {
    finishPackage(launch.kind, {});
    return;
  }
  packageJob_.reset(launch.job);
  packageOperation_ = {{"running", true}, {"message",
      launch.kind == UkeQtPackageCheck ? i18n("Checking for updates…") :
      launch.kind == UkeQtPackageSwitch ? i18n("Changing the update channel…") : i18n("Installing system updates…")}};
  packageNotifier_ = std::make_unique<QSocketNotifier>(
      uke_qt_package_job_fd(packageJob_.get()), QSocketNotifier::Read, this);
  connect(packageNotifier_.get(), &QSocketNotifier::activated, this, [this, kind = launch.kind] {
    if (!packageJob_) return;
    if (auto *result = uke_qt_package_job_take(packageJob_.get())) {
      auto *notifier = packageNotifier_.release();
      notifier->setEnabled(false);
      notifier->disconnect(this);
      notifier->deleteLater();
      packageJob_.reset();
      finishPackage(kind, packageReport(result));
    }
  });
  emit changed();
}

void Settings::finishPackage(std::uint32_t kind, const QJsonObject &report) {
  const bool preview = kind == UkeQtPackageCheck;
  const bool switchChannel = kind == UkeQtPackageSwitch;
  const bool confirmed = report.value("confirmed").toBool();
  QVariantList packages;
  const auto items = report.value("packages").toArray();
  for (const auto &package : items)
    packages << safe(package.toString().left(240).toStdString());
  auto detail = report.value("detail").toString().trimmed().left(750);
  if (!confirmed && detail.isEmpty())
    detail = i18n("Administrator authorization was cancelled or the update service could not start.");
  if (detail.contains("thirparty-repos-orcaslicer") && detail.contains("obsoletes"))
    detail = i18n("The new repository package conflicts with an older OrcaSlicer repository package. The system update is paused.");
  const auto message = confirmed ? (preview ? (packages.isEmpty() ? i18n("The system is up to date.") : i18n("Updates are available.")) :
      switchChannel ? i18n("Update channel changed.") : i18n("System update complete.")) :
      switchChannel ? i18n("Could not change the update channel.") : i18n("The update task could not be completed.");
  packageOperation_ = {{"running", false}, {"error", !confirmed}, {"message", message},
                       {"packages", packages}, {"detail", confirmed ? QString() : safe(detail.toStdString())}};
  if (confirmed && !preview && topic_ && topic_->id == "updates") refresh();
  else emit changed();
}
}
