// SPDX-License-Identifier: MIT
#pragma once

#include <QLocalSocket>
#include <QProcess>
#include <QStringConverter>
#include <QTemporaryDir>
#include <QTimer>
#include <QUrl>
#include <memory>

namespace uq {

class LocalAiSession : public QObject {
  Q_OBJECT
  Q_PROPERTY(bool available READ available CONSTANT)
  Q_PROPERTY(bool vulkanAvailable READ vulkanAvailable CONSTANT)
  Q_PROPERTY(bool busy READ busy NOTIFY changed)
  Q_PROPERTY(QString message READ message NOTIFY changed)
  Q_PROPERTY(QString answer READ answer NOTIFY changed)

public:
  explicit LocalAiSession(QObject *parent = nullptr);
  ~LocalAiSession() override;

  bool available() const;
  bool vulkanAvailable() const;
  bool busy() const;
  QString message() const { return message_; }
  QString answer() const { return answer_; }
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
  QLocalSocket health_;
  QTimer probe_;
  QTimer deadline_;
  std::unique_ptr<QTemporaryDir> runtime_;
  QString socketPath_;
  QByteArray location_;
  QByteArray prompt_;
  QStringDecoder decoder_{QStringDecoder::Utf8};
  QString message_;
  QString answer_;

  void readLocation();
  void checkHealth();
  void readAnswer();
  void stop(QString message);
  void finishIfStopped();
};

} // namespace uq
