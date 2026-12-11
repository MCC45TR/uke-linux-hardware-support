// SPDX-License-Identifier: MIT
#include "hdr-conversion.hpp"
#include <QDir>
#include <QFileInfo>
#include <KLocalizedString>

namespace uq {
namespace {
const auto converterPath = QStringLiteral("/usr/bin/ukectl");

QString localFile(const QUrl &url) {
  if (!url.isLocalFile() || !url.authority().isEmpty()) return {};
  const auto path = url.toLocalFile();
  return QDir::isAbsolutePath(path) && !path.contains(QChar::Null) ? path : QString();
}
} // namespace

HdrConversion::HdrConversion(QObject *parent) : QObject(parent) {
  converter_.setStandardInputFile(QProcess::nullDevice());
  converter_.setStandardOutputFile(QProcess::nullDevice());
  connect(&converter_, &QProcess::readyReadStandardError, this, &HdrConversion::readError);
  connect(&converter_, &QProcess::started, this, [this] {
    if (stopping_) converter_.terminate();
  });
  connect(&converter_, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
    if (error == QProcess::FailedToStart) finish(i18n("Could not start Uke Control’s video converter."));
  });
  connect(&converter_, &QProcess::finished, this, [this](int code, QProcess::ExitStatus exit) {
    readError();
    if (exit == QProcess::NormalExit && code == 0) {
      finish(i18n("Saved %1.", outputName_));
    } else if (stopping_ && (code == 130 || exit == QProcess::CrashExit)) {
      finish(i18n("Conversion canceled."));
    } else {
      const auto detail = QString::fromUtf8(detail_).trimmed();
      finish(detail.isEmpty() ? i18n("Conversion failed.") : detail);
    }
  });
}

HdrConversion::~HdrConversion() {
  disconnect(&converter_, nullptr, this, nullptr);
  if (converter_.state() == QProcess::Starting) converter_.waitForStarted(1000);
  if (converter_.state() == QProcess::Running) {
    // The native converter reaps its encoding stages and removes its temporary file on SIGTERM.
    converter_.terminate();
    converter_.waitForFinished(11000);
  }
}

bool HdrConversion::available() const {
  return QFileInfo(converterPath).isExecutable() &&
      QFileInfo(QStringLiteral("/usr/bin/ffmpeg")).isExecutable() &&
      QFileInfo(QStringLiteral("/usr/bin/ffprobe")).isExecutable();
}

void HdrConversion::start(const QUrl &source, const QUrl &destination, const QString &extension, int bitrate) {
  if (busy_) return;
  const auto input = localFile(source);
  const auto output = localFile(destination);
  const QFileInfo destinationFile(output);
  const bool mkv = extension == QLatin1String("mkv");
  if (!available()) {
    finish(i18n("Install Fedora’s ffmpeg-free package to convert video."));
    return;
  }
  if (input.isEmpty() || output.isEmpty() || !QFileInfo(input).isFile()) {
    finish(i18n("Choose a local input video and a new output file."));
    return;
  }
  if ((!mkv && extension != QLatin1String("webm")) || destinationFile.suffix() != extension ||
      bitrate < 0 || bitrate > 2147483 || (bitrate > 0 && !mkv)) {
    finish(i18n("Choose a filename that matches the selected output format."));
    return;
  }
  if (destinationFile.exists() || destinationFile.isSymLink()) {
    finish(i18n("The output file already exists. Choose a new filename."));
    return;
  }

  QStringList args{QStringLiteral("video"), QStringLiteral("hdr-to-sdr"), input, output};
  if (bitrate > 0) args << QStringLiteral("--iris-h264") << QString::number(bitrate);
  outputName_ = destinationFile.fileName();
  detail_.clear();
  status_ = i18n("Converting HDR video…");
  busy_ = true;
  converter_.start(converterPath, args);
  emit changed();
}

void HdrConversion::cancel() {
  if (!busy_ || stopping_) return;
  stopping_ = true;
  status_ = i18n("Canceling conversion…");
  if (converter_.state() == QProcess::Running) converter_.terminate();
  emit changed();
}

void HdrConversion::readError() {
  constexpr qsizetype errorLimit = 1536;
  // Keep the last diagnostics, where the converter reports the failed stage.
  const auto tail = converter_.readAllStandardError().right(errorLimit);
  detail_ = (detail_ + tail).right(errorLimit);
}

void HdrConversion::finish(const QString &status) {
  busy_ = stopping_ = false;
  status_ = status;
  emit changed();
}
} // namespace uq
