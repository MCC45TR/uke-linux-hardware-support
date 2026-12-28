// SPDX-License-Identifier: MIT
#pragma once
#include "process-group.hpp"

#include <QElapsedTimer>
#include <QLocalSocket>
#include <QProcess>
#include <QStringConverter>
#include <QTemporaryDir>
#include <QTimer>
#include <QUrl>
#include <QVariantMap>
#include <memory>

namespace uq {

class LocalAiSession : public QObject {
  Q_OBJECT
  Q_PROPERTY(bool available READ available CONSTANT)
  Q_PROPERTY(bool vulkanAvailable READ vulkanAvailable CONSTANT)
  Q_PROPERTY(bool busy READ busy NOTIFY changed)
  Q_PROPERTY(QString message READ message NOTIFY changed)
  Q_PROPERTY(QString answer READ answer NOTIFY changed)
  Q_PROPERTY(QVariantMap timings READ timings NOTIFY changed)

public:
  explicit LocalAiSession(QObject *parent = nullptr);
  ~LocalAiSession() override;

  bool available() const;
  bool vulkanAvailable() const;
  bool busy() const;
  QString message() const { return message_; }
  QString answer() const { return answer_; }
  QVariantMap timings() const { return timings_; }
  void run(const QUrl &model, const QString &prompt, bool vulkan,
           int contextTokens, const QString &cacheFormat, const QString &gpuLayers);
  Q_INVOKABLE void cancel();
  void reset();

signals:
  void changed();

private:
  enum class Phase { idle, loading, generating, stopping };
  Phase phase_ = Phase::idle;
  QProcess server_;
  QProcess client_;
  ProcessGroup serverGroup_, clientGroup_;
  ProcessGroup &group(QProcess &process) { return &process == &server_ ? serverGroup_ : clientGroup_; }
  QLocalSocket health_;
  QTimer probe_;
  int probeDelay_ = 0;
  QTimer deadline_;
  std::unique_ptr<QTemporaryDir> runtime_;
  QString socketPath_;
  QByteArray location_;
  QByteArray prompt_;
  QStringDecoder decoder_{QStringDecoder::Utf8};
  QString message_;
  QString answer_;
  QElapsedTimer phaseClock_;
  QVariantList timingModelKey_;
  QVariantList timingRequestKey_;
  QVariantMap timings_;
  QString timingModelPath_;
  QString timingBackend_;
  QString timingLayers_;
  qint64 loadMs_ = 0;
  qint64 firstResponseMs_ = -1;

  void readLocation();
  void checkHealth();
  void readAnswer();
  void recordTiming();
  void stop(QString message);
  void finishIfStopped();
};

} // namespace uq
