// SPDX-License-Identifier: MIT
#pragma once
#include <QProcess>
#include <QUrl>

namespace uq {
class HdrConversion : public QObject {
  Q_OBJECT
  Q_PROPERTY(bool available READ available CONSTANT)
  Q_PROPERTY(bool busy READ busy NOTIFY changed)
  Q_PROPERTY(bool stopping READ stopping NOTIFY changed)
  Q_PROPERTY(QString status READ status NOTIFY changed)

public:
  explicit HdrConversion(QObject *parent = nullptr);
  ~HdrConversion() override;

  bool available() const;
  bool busy() const { return busy_; }
  bool stopping() const { return stopping_; }
  QString status() const { return status_; }
  void start(const QUrl &source, const QUrl &destination, const QString &extension, int bitrate);
  Q_INVOKABLE void cancel();

signals:
  void changed();

private:
  QProcess converter_;
  bool busy_ = false;
  bool stopping_ = false;
  QString outputName_;
  QString status_;
  QByteArray detail_;

  void readError();
  void finish(const QString &status);
};
} // namespace uq
