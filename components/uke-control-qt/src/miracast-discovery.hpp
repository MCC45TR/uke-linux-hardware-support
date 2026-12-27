// SPDX-License-Identifier: MIT
#pragma once

#include "native.hpp"
#include <QElapsedTimer>
#include <QObject>
#include <QSocketNotifier>
#include <QVariantList>
#include <memory>

namespace uq {

class MiracastDiscovery final : public QObject {
  Q_OBJECT
  Q_PROPERTY(bool androidAutoAvailable READ androidAutoAvailable NOTIFY changed)
  Q_PROPERTY(bool androidAutoActive READ androidAutoActive NOTIFY changed)
  Q_PROPERTY(bool visibilityAvailable READ visibilityAvailable NOTIFY changed)
  Q_PROPERTY(bool receiving READ receiving NOTIFY changed)
  Q_PROPERTY(bool scanning READ scanning NOTIFY changed)
  Q_PROPERTY(QVariantList receivers READ receivers NOTIFY changed)
  Q_PROPERTY(QString status READ status NOTIFY changed)
  Q_PROPERTY(bool sharing READ sharing NOTIFY changed)
  Q_PROPERTY(int maximumHeight READ maximumHeight WRITE setMaximumHeight NOTIFY changed)
public:
  int maximumHeight() const { return maximumHeight_; }
  void setMaximumHeight(int height) {
    if (!sharing() && (height == 1080 || height == 1440 || height == 2160) && height != maximumHeight_) {
      maximumHeight_ = height;
      emit changed();
    }
  }
  explicit MiracastDiscovery(QObject *parent = nullptr);
  ~MiracastDiscovery() override;

  bool scanning() const { return scanNotifier_ != nullptr; }
  QVariantList receivers() const;
  QString status() const { return status_; }
  bool sharing() const { return sender_ != nullptr; }

  bool androidAutoAvailable() const { return uke_qt_android_auto_available(); }
  bool androidAutoActive() const { return androidAuto_ && sharing(); }
  bool startAndroidAuto();
  bool visibilityAvailable() const { return uke_qt_miracast_visibility_available(); }
  bool receiving() const { return receiving_; }
  void start(bool receive = false, bool visible = false);
  bool connectReceiver(const QString &peer, const QString &mode, const QString &file = {});
  Q_INVOKABLE void stop();
  Q_INVOKABLE void disconnectReceiver();
  static bool isAvailableSink(const QByteArray &informationElements);

signals:
  void changed();

private:
  void finish(const QString &status);
  void activateReceiver();
  void finishSharing(const QString &status);
  bool currentSender(std::uint64_t generation) const { return sender_ && generation == senderGeneration_; }
  void senderEvents(std::uint64_t generation);
  void stopSender();

  std::unique_ptr<UkeQtMiracastScan, decltype(&uke_qt_miracast_scan_drop)> scan_{nullptr, uke_qt_miracast_scan_drop};
  std::unique_ptr<QSocketNotifier> scanNotifier_;
  QElapsedTimer connectionTime_;
  int maximumHeight_ = 1080;
  bool receiving_ = false;
  bool androidAuto_ = false;
  bool linkReady_ = false;
  bool sourceReady_ = false;
  QString receiverPath_;
  QString status_;
  std::uint64_t senderGeneration_ = 0;
  std::unique_ptr<UkeQtMiracastSender, decltype(&uke_qt_miracast_sender_drop)> sender_{nullptr, uke_qt_miracast_sender_drop};
  std::unique_ptr<QSocketNotifier> senderNotifier_;
  std::unique_ptr<UkeQtMiracastLink, decltype(&uke_qt_miracast_link_drop)> link_{nullptr, uke_qt_miracast_link_drop};
  std::unique_ptr<QSocketNotifier> linkNotifier_;
};

} // namespace uq
