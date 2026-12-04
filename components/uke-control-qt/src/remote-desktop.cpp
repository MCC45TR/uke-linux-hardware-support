// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include <KLocalizedString>
#include <QProcess>
#include <QRegularExpression>
#include <QtConcurrent/QtConcurrentRun>

namespace uq {
namespace {
QVariantMap shareResult(const QString &action, const QByteArray &bytes) {
  if (bytes.size() > 512) return {{"message", i18n("Could not verify desktop sharing.")}};
  const auto output = QString::fromUtf8(bytes.trimmed());
  if ((output == "No background KRDP share is active." && action != "start") ||
      (output == "Background KRDP share stopped." && action == "stop"))
    return {{"known", true}, {"sharing", false}};

  static const QRegularExpression listening(QRegularExpression::anchoredPattern(
      QStringLiteral("Background KRDP share is listening on 127[.]0[.]0[.]1:([0-9]{4,5})(?: for up to [0-9]{1,3} minutes)?[.]")));
  const auto match = listening.match(output);
  if (match.hasMatch() && action != "stop") {
    const int port = match.captured(1).toInt();
    if (port >= 1024 && port <= 65535)
      return {{"known", true}, {"sharing", true}, {"port", port}};
  }

  static const QRegularExpression unverified(QRegularExpression::anchoredPattern(
      QStringLiteral("Background KRDP share is (?:active|activating|deactivating|reloading|maintenance), with no verified listener[.]")));
  if (action == "status" && unverified.match(output).hasMatch())
    return {{"known", true}, {"sharing", true}, {"message", i18n("Sharing has no verified loopback listener.")}};
  return {{"message", i18n("Could not verify desktop sharing.")}};
}

QVariantMap runShare(const QString &action, int minutes) {
  const auto args = action == "start"
      ? QStringList{"--background", "--minutes", QString::number(minutes)}
      : QStringList{action};
  QProcess process;
  process.start(QStringLiteral("/usr/bin/uke-krdp-share"), args);
  if (!process.waitForStarted(1000))
    return {{"message", i18n("The installed Uke Control Core has no desktop sharing helper.")}};
  if (process.waitForFinished(action == "start" ? 45000 : 25000)) {
    if (process.exitStatus() == QProcess::NormalExit && process.exitCode() == 0)
      return shareResult(action, process.readAllStandardOutput());
    const auto error = QString::fromUtf8(process.readAllStandardError().trimmed());
    if (error.contains("Install Fedora KRDP and configure KDE Remote Desktop."))
      return {{"message", i18n("Install Fedora KRDP and configure KDE Remote Desktop.")}};
    if (error.contains("before opening its loopback listener") || error.contains("did not open a verified loopback listener"))
      return {{"message", i18n("The share did not start. Check the login and certificate in KDE Remote Desktop.")}};
  }
  return shareResult(action, {});
}
}

void Settings::runRemoteDesktop(const QString &action, int minutes) {
  const bool start = action == "start";
  const bool mutating = start || action == "stop";
  if (!topic_ || topic_->id != "remote-desktop" || remoteDesktop_.value("busy").toBool() ||
      (!mutating && action != "status") || (start && (minutes < 1 || minutes > 120)) ||
      (mutating && restricted_))
    return;
  if (fixture_.enabled) {
    if (mutating) return;
    const auto result = fixture_.result("remote-desktop.status");
    remoteDesktop_ = shareResult(action,
        result.exit_status == 0 ? QByteArray::fromStdString(result.output) : QByteArray{});
    emit remoteDesktopChanged();
    return;
  }

  connect(&remoteDesktopJob_, &QFutureWatcher<QVariantMap>::finished, this, [this] {
    remoteDesktop_ = remoteDesktopJob_.result();
    emit remoteDesktopChanged();
  }, Qt::SingleShotConnection);
  remoteDesktop_ = {{"busy", true}};
  remoteDesktopJob_.setFuture(QtConcurrent::run(runShare, action, minutes));
  emit remoteDesktopChanged();
}
}
