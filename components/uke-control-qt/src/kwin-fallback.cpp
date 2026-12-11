// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include <KLocalizedString>
#include <QJsonDocument>
#include <QProcess>
#include <QtConcurrent/QtConcurrentRun>

namespace uq {
namespace {
QVariantMap fallbackResult(const QString &profile, const QString &action, const QByteArray &output) {
  const auto failure = QVariantMap{{"profile", profile}, {"message", i18n("Could not read or change the selected KWin profile.")}};
  if (output.size() > 1024) return failure;
  const auto json = QJsonDocument::fromJson(output).object();
  const auto state = json.value("state").toString();
  const auto effect = json.value("effect").toString();
  const bool configured = state == "configured";
  if (json.value("schema") != "org.uke.control.kwin-fallback.v1" || json.value("profile") != profile ||
      (!configured && state != "unconfigured") ||
      (effect != "next_compositor_start" && effect != "next_user_manager_reload") ||
      (effect == "next_user_manager_reload" && action != "restore") ||
      (action == "enable" && !configured) || (action == "restore" && configured))
    return failure;
  return {{"profile", profile}, {"known", true}, {"configured", configured},
          {"reloadPending", effect == "next_user_manager_reload"}};
}

QVariantMap runFallback(const QString &profile, const QString &action) {
  QProcess process;
  process.start(QStringLiteral("/usr/bin/uke-kwin-fallback"), {action, profile});
  if (!process.waitForStarted(1000))
    return {{"profile", profile}, {"message", i18n("The installed Uke Control Core has no KWin profile helper.")}};

  // The helper bounds each systemd operation and can roll back a failed enable.
  const int timeout = action == "status" ? 5000 : 90000;
  if (process.waitForFinished(timeout)) {
    if (process.exitStatus() == QProcess::NormalExit && process.exitCode() == 0)
      return fallbackResult(profile, action, process.readAllStandardOutput());
    const auto error = process.readAllStandardError().trimmed();
    if (error == "An unmanaged file occupies the profile path.")
      return {{"profile", profile}, {"message", i18n("This profile path contains a file managed outside Uke Control.")}};
    if (error == "The selected profile supports Fedora KWin 6.8.3 and 6.8.4.")
      return {{"profile", profile}, {"message", i18n("The selected profile is unavailable for this KWin version.")}};
    if (error == "Restore the conflicting KWin overlay profile first.")
      return {{"profile", profile}, {"message", profile == "overlays-off"
          ? i18n("Restore Hardware video scanout before configuring this profile.")
          : i18n("Restore Hardware overlays off before configuring this profile.")}};
    if (profile == "overlays-off" && error.startsWith("Choose direct-scanout-off, "))
      return {{"profile", profile}, {"message", i18n("The hardware overlay fallback requires an updated Uke Control Core.")}};
  }
  return fallbackResult(profile, action, {});
}
}

void Settings::runKwinFallback(const QString &profile, const QString &action) {
  static const QStringList profiles{"direct-scanout-off", "software-cursor", "buffer-age-off", "plane-color-off",
                                    "compatibility", "overlays-off", "video-scanout"};
  const bool mutating = action == "enable" || action == "restore";
  if (!topic_ || topic_->id != "display" || kwinFallback_.value("busy").toBool() ||
      !profiles.contains(profile) || (!mutating && action != "status") || (mutating && restricted_))
    return;
  if (fixture_.enabled) {
    if (mutating) return;
    const auto result = fixture_.result("kwin-fallback.status." + profile.toStdString());
    kwinFallback_ = fallbackResult(profile, action,
        result.exit_status == 0 ? QByteArray::fromStdString(result.output) : QByteArray{});
    emit kwinFallbackChanged();
    return;
  }

  connect(&kwinFallbackJob_, &QFutureWatcher<QVariantMap>::finished, this, [this] {
    kwinFallback_ = kwinFallbackJob_.result();
    emit kwinFallbackChanged();
  }, Qt::SingleShotConnection);
  kwinFallback_ = {{"profile", profile}, {"busy", true}};
  kwinFallbackJob_.setFuture(QtConcurrent::run(runFallback, profile, action));
  emit kwinFallbackChanged();
}
}
