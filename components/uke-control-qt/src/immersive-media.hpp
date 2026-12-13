// SPDX-License-Identifier: MIT
#pragma once
#include <QProcess>
#include <QUrl>

namespace uq {
class ImmersiveMedia : public QObject {
  Q_OBJECT
  Q_PROPERTY(bool busy READ busy NOTIFY changed)
  Q_PROPERTY(bool playing READ playing NOTIFY changed)
  Q_PROPERTY(bool vision READ vision NOTIFY changed)
  Q_PROPERTY(bool atmos READ atmos NOTIFY changed)
  Q_PROPERTY(QString name READ name NOTIFY changed)
  Q_PROPERTY(QString status READ status NOTIFY changed)
public:
  explicit ImmersiveMedia(QObject *parent = nullptr);
  ~ImmersiveMedia() override;
  bool busy() const { return busy_; }
  bool playing() const { return playing_; }
  bool vision() const { return vision_; }
  bool atmos() const { return atmos_; }
  QString name() const;
  QString status() const { return status_; }
  void inspect(const QUrl &url);
  void play(bool sdr, bool headphones);
  Q_INVOKABLE void stop();
signals:
  void changed();
private:
  QProcess process_;
  QString source_, status_;
  bool busy_ = false, playing_ = false, vision_ = false, atmos_ = false, stopped_ = false;
  void run(const QStringList &args);
  void finish(bool success);
};
}
