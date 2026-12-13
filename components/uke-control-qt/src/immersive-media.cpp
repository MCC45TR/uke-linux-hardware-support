// SPDX-License-Identifier: MIT
#include "immersive-media.hpp"
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <KLocalizedString>
#include <csignal>

namespace uq {
ImmersiveMedia::ImmersiveMedia(QObject *parent) : QObject(parent) {
  process_.setUnixProcessParameters(QProcess::UnixProcessFlag::CreateNewSession);
  process_.setStandardErrorFile(QProcess::nullDevice());
  connect(&process_, &QProcess::started, this, [this] {
    if (stopped_) stop();
  });
  connect(&process_, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
    if (error == QProcess::FailedToStart) finish(false);
  });
  connect(&process_, &QProcess::finished, this, [this](int code, QProcess::ExitStatus exit) {
    finish(exit == QProcess::NormalExit && code == 0);
  });
}
ImmersiveMedia::~ImmersiveMedia() {
  if (busy_) {
    stop();
    process_.waitForFinished(1500);
  }
}
QString ImmersiveMedia::name() const { return QFileInfo(source_).fileName(); }
void ImmersiveMedia::run(const QStringList &args) {
  busy_ = true;
  stopped_ = false;
  process_.start(QStringLiteral("/usr/bin/ukectl"), args, QIODevice::ReadOnly);
  Q_EMIT changed();
}
void ImmersiveMedia::inspect(const QUrl &url) {
  if (busy_) return;
  source_.clear();
  vision_ = atmos_ = false;
  const QFileInfo info(url.toLocalFile());
  if (!url.isLocalFile() || !url.authority().isEmpty() || !info.isAbsolute() ||
      info.filePath().contains(QChar::Null) || !info.isFile() || !info.isReadable()) {
    status_ = i18n("Choose a readable local media file.");
    Q_EMIT changed();
    return;
  }
  source_ = info.absoluteFilePath();
  status_ = i18n("Checking video frames and audio objects…");
  run({QStringLiteral("media"), QStringLiteral("inspect"), source_});
}
void ImmersiveMedia::play(bool sdr, bool headphones) {
  if (busy_ || (!vision_ && !atmos_)) return;
  playing_ = true;
  status_ = i18n("Playing in mpv.");
  run({QStringLiteral("media"), QStringLiteral("play"), source_,
       vision_ ? (sdr ? QStringLiteral("sdr") : QStringLiteral("auto")) : QStringLiteral("off"),
       atmos_ ? (headphones ? QStringLiteral("headphones") : QStringLiteral("stereo")) : QStringLiteral("off")});
}
void ImmersiveMedia::stop() {
  if (!busy_) return;
  stopped_ = true;
  // Only signal the private process group created for this playback.
  const auto pid = process_.processId();
  if (pid > 1) ::kill(-static_cast<pid_t>(pid), SIGTERM);
}
void ImmersiveMedia::finish(bool success) {
  const auto result = QJsonDocument::fromJson(process_.readAllStandardOutput()).object();
  if (stopped_) {
    status_ = i18n("Media session stopped.");
  } else if (playing_) {
    status_ = success ? i18n("Playback finished.") : i18n("Playback failed. Check the codecs and audio output.");
  } else if (success && result.value("vision").isBool() && result.value("atmos").isBool()) {
    vision_ = result.value("vision").toBool();
    atmos_ = result.value("atmos").toBool();
    if (vision_ && atmos_) status_ = i18n("Dolby Vision and E-AC-3 JOC detected.");
    else if (vision_) status_ = i18n("Dolby Vision detected. No supported Atmos track found.");
    else if (atmos_) status_ = i18n("Dolby Atmos (E-AC-3 JOC) detected. No decoded Vision metadata found.");
    else if (result.value("video").toString() == QStringLiteral("hevc"))
      status_ = i18n("No decoded Vision metadata. This file needs a compatible HEVC decoder.");
    else status_ = i18n("No supported Dolby Vision or E-AC-3 JOC data found in the sample.");
  } else {
    status_ = i18n("Could not inspect this file. Check its format and the installed codecs.");
  }
  playing_ = busy_ = false;
  Q_EMIT changed();
}
}
