// SPDX-License-Identifier: MIT
#include "miracast-discovery.hpp"

#include <KLocalizedString>
#include <QDebug>
#include <QJsonArray>
#include <QJsonDocument>
#include <algorithm>
#include <memory>

namespace uq {
MiracastDiscovery::MiracastDiscovery(QObject *parent) : QObject(parent) {}

MiracastDiscovery::~MiracastDiscovery() = default;

QVariantList MiracastDiscovery::receivers() const {
  const std::unique_ptr<char, decltype(&uke_qt_text_drop)> peers(
      scan_ ? uke_qt_miracast_scan_peers(scan_.get()) : nullptr, uke_qt_text_drop);
  auto result = peers ? QJsonDocument::fromJson(QByteArray(peers.get())).array().toVariantList() : QVariantList{};
  std::sort(result.begin(), result.end(), [](const QVariant &a, const QVariant &b) {
    return QString::localeAwareCompare(a.toMap().value("name").toString(), b.toMap().value("name").toString()) < 0;
  });
  return result;
}

bool MiracastDiscovery::isAvailableSink(const QByteArray &elements) {
  return uke_qt_wfd_available_sink(reinterpret_cast<const std::uint8_t *>(elements.constData()),
                                   static_cast<std::size_t>(elements.size()));
}

bool MiracastDiscovery::startAndroidAuto() {
  if (sharing() || scanning() || !androidAutoAvailable())
    return false;
  sender_.reset(uke_qt_android_auto_start());
  if (!sender_)
    return false;
  androidAuto_ = true;
  const auto generation = ++senderGeneration_;
  senderNotifier_ = std::make_unique<QSocketNotifier>(
      uke_qt_miracast_sender_fd(sender_.get()), QSocketNotifier::Read, this);
  connect(senderNotifier_.get(), &QSocketNotifier::activated, this, [this, generation] {
    if (!currentSender(generation)) return;
    const auto event = uke_qt_miracast_sender_take(sender_.get());
    if (event.kind == UkeQtHeadUnitIdentityMissing) {
      finishSharing(i18nd("uke-control-qt", "Android Auto needs an authorized head unit certificate, key and phone trust anchor in ~/.config/openauto."));
      return;
    }
    if (event.kind != UkeQtMiracastIdle)
      finishSharing(event.kind == UkeQtMiracastDisconnected
        ? i18nd("uke-control-qt", "Android Auto closed.") : i18nd("uke-control-qt", "Android Auto could not start."));
  });
  status_ = i18nd("uke-control-qt", "Connect your phone and follow the instructions in OpenAuto.");
  emit changed();
  return true;
}

void MiracastDiscovery::start(bool receive, bool visible) {
  if (sharing() || scanning())
    return;
  receiving_ = receive;
  scan_.reset(receive ? uke_qt_miracast_sources_start(visible) : uke_qt_miracast_scan_start());
  if (!scan_) {
    status_ = i18nd("uke-control-qt", "Wi-Fi Direct discovery could not start in this desktop session.");
    emit changed();
    return;
  }
  status_.clear();
  scanNotifier_ = std::make_unique<QSocketNotifier>(uke_qt_miracast_scan_fd(scan_.get()), QSocketNotifier::Read, this);
  connect(scanNotifier_.get(), &QSocketNotifier::activated, this, [this] {
    switch (uke_qt_miracast_scan_take(scan_.get())) {
    case UkeQtMiracastScanPending:
      break;
    case UkeQtMiracastScanReceivers:
      emit changed();
      break;
    case UkeQtMiracastScanFinished:
      finish(!receivers().isEmpty() ? QString() : receiving_ ? i18nd("uke-control-qt", "No available Miracast sources found.")
          : i18nd("uke-control-qt", "No available Miracast receivers found."));
      break;
    case UkeQtMiracastScanNoNetwork:
      finish(i18nd("uke-control-qt", "NetworkManager could not provide a Wi-Fi Direct device."));
      break;
    case UkeQtMiracastScanNoP2p:
      finish(i18nd("uke-control-qt", "Wi-Fi Direct is unavailable in this session."));
      break;
    case UkeQtMiracastVisibilityFailed:
      finish(i18nd("uke-control-qt", "Could not announce this tablet. Check authorization or try Receive on this tablet."));
      break;
    case UkeQtMiracastScanStartFailed:
      finish(i18nd("uke-control-qt", "Wi-Fi Direct discovery could not start in this desktop session."));
      break;
    }
  });
  emit changed();
}

void MiracastDiscovery::stop() {
  if (scanning())
    finish(QString());
}

void MiracastDiscovery::finish(const QString &status) {
  if (auto *notifier = scanNotifier_.release()) {
    notifier->setEnabled(false);
    notifier->disconnect(this);
    notifier->deleteLater();
  }
  if (scan_)
    uke_qt_miracast_scan_stop(scan_.get());
  status_ = status;
  emit changed();
}

bool MiracastDiscovery::connectReceiver(const QString &peer, const QString &mode, const QString &file) {
  if (sharing() || !scan_)
    return false;
  const auto captureMode = mode.toUtf8();
  if (!uke_qt_miracast_scan_can_connect(scan_.get(), peer.toUtf8().constData(), captureMode.constData()))
    return false;
  stop();
  connectionTime_.start();
  qInfo() << "Uke Miracast receiver selected";
  sourceReady_ = linkReady_ = false;
  receiverPath_ = peer;
  const auto filename = file.toUtf8();
  sender_.reset(uke_qt_miracast_sender_start(
      reinterpret_cast<const std::uint8_t *>(captureMode.constData()), captureMode.size(),
      reinterpret_cast<const std::uint8_t *>(filename.constData()), filename.size(), maximumHeight_));
  if (!sender_) {
    status_ = i18nd("uke-control-qt", "Miracast media support could not start.");
    emit changed();
    return false;
  }
  const auto generation = ++senderGeneration_;
  senderNotifier_ = std::make_unique<QSocketNotifier>(
      uke_qt_miracast_sender_fd(sender_.get()), QSocketNotifier::Read, this);
  connect(senderNotifier_.get(), &QSocketNotifier::activated, this, [this, generation] {
    senderEvents(generation);
  });
  // Start negotiation on explicit receiver selection. The sender keeps the
  // link queued until Plasma approves the selected source or the file is ready.
  status_ = receiving_ ? i18nd("uke-control-qt", "Accept the connection on the sending device.")
                       : mode == "file" ? i18nd("uke-control-qt", "Preparing media and connecting to the display…")
                           : i18nd("uke-control-qt", "Approve sharing in Plasma and accept the request on the display.");
  activateReceiver();
  if (!currentSender(generation)) return false;
  emit changed();
  return true;
}

void MiracastDiscovery::senderEvents(std::uint64_t generation) {
  while (currentSender(generation)) {
    const auto event = uke_qt_miracast_sender_take(sender_.get());
    switch (event.kind) {
    case UkeQtMiracastIdle:
      return;
    case UkeQtMiracastPortalReady:
      sourceReady_ = true;
      qInfo() << "Uke Miracast source ready after" << connectionTime_.elapsed() << "ms";
      status_ = receiving_ ? i18nd("uke-control-qt", "Waiting for the source to start playback…") : linkReady_ ? i18nd("uke-control-qt", "Waiting for the receiver to start playback…")
                           : i18nd("uke-control-qt", "Accept the connection on the display.");
      emit changed();
      break;
    case UkeQtMiracastStreaming:
      status_ = receiving_ ? i18nd("uke-control-qt", "Receiving at %1 × %2, %3 fps", QString::number(event.width),
                     QString::number(event.height), QString::number(event.fps))
          : i18nd("uke-control-qt", "Sharing at %1 × %2, %3 fps", QString::number(event.width),
                     QString::number(event.height), QString::number(event.fps));
      emit changed();
      break;
    case UkeQtHeadUnitIdentityMissing:
    case UkeQtMiracastStartFailed:
      finishSharing(i18nd("uke-control-qt", "Miracast media support could not start."));
      return;
    case UkeQtMiracastInvalidStatus:
      finishSharing(i18nd("uke-control-qt", "Miracast returned an invalid status."));
      return;
    case UkeQtMiracastDisconnected:
      finishSharing(i18nd("uke-control-qt", "The wireless display disconnected."));
      return;
    case UkeQtMiracastLinkFailed:
      finishSharing(i18nd("uke-control-qt", "The Wi-Fi Direct connection has no usable IPv4 address."));
      return;
    case UkeQtMiracastTimedOut:
      finishSharing(i18nd("uke-control-qt", "Miracast connection did not become ready."));
      return;
    default:
      finishSharing(i18nd("uke-control-qt", "Miracast playback ended unexpectedly."));
      return;
    }
  }
}

void MiracastDiscovery::activateReceiver() {
  const auto generation = senderGeneration_;
  link_.reset(uke_qt_miracast_link_start(scan_.get(), receiverPath_.toUtf8().constData(), maximumHeight_ > 1080));
  if (!link_) {
    finishSharing(i18nd("uke-control-qt", "NetworkManager could not connect to the wireless display."));
    return;
  }
  linkNotifier_ = std::make_unique<QSocketNotifier>(uke_qt_miracast_link_fd(link_.get()), QSocketNotifier::Read, this);
  connect(linkNotifier_.get(), &QSocketNotifier::activated, this, [this, generation] {
    if (!currentSender(generation))
      return;
    const auto event = uke_qt_miracast_link_take(link_.get());
    switch (event.status) {
    case UkeQtMiracastLinkPending:
    case UkeQtMiracastLinkCancelled:
      return;
    case UkeQtMiracastLinkReady:
      if (uke_qt_miracast_sender_reserve_link(sender_.get()) &&
          uke_qt_miracast_sender_link(sender_.get(), event.address, event.prefix)) {
        linkReady_ = true;
        qInfo() << "Uke Miracast link ready after" << connectionTime_.elapsed() << "ms";
        status_ = receiving_ ? i18nd("uke-control-qt", "Waiting for the source to start playback…") : sourceReady_ ? i18nd("uke-control-qt", "Waiting for the receiver to start playback…")
                               : i18nd("uke-control-qt", "Display connected. Waiting for the source…");
        emit changed();
        return;
      }
      [[fallthrough]];
    case UkeQtMiracastNoAddress:
      finishSharing(i18nd("uke-control-qt", "The Wi-Fi Direct connection has no usable IPv4 address."));
      return;
    case UkeQtMiracastActivationFailed:
      finishSharing(i18nd("uke-control-qt", "NetworkManager could not connect to the wireless display."));
      return;
    case UkeQtMiracastNegotiationTimeout:
      finishSharing(i18nd("uke-control-qt", "Wi-Fi Direct setup timed out. Check that the display is ready and search again."));
      return;
    case UkeQtMiracastLinkLost:
      finishSharing(i18nd("uke-control-qt", "The Wi-Fi Direct connection ended."));
      return;
    }
  });
}

void MiracastDiscovery::disconnectReceiver() {
  if (sender_)
    finishSharing(androidAuto_ ? i18nd("uke-control-qt", "Android Auto closed.") : i18nd("uke-control-qt", "Wireless display disconnected."));
}

void MiracastDiscovery::finishSharing(const QString &status) {
  if (auto *notifier = linkNotifier_.release()) {
    notifier->setEnabled(false);
    notifier->disconnect(this);
    notifier->deleteLater();
  }
  link_.reset();
  stopSender();
  status_ = status;
  emit changed();
}

void MiracastDiscovery::stopSender() {
  androidAuto_ = false;
  if (auto *notifier = senderNotifier_.release()) {
    notifier->setEnabled(false);
    notifier->disconnect(this);
    notifier->deleteLater();
  }
  sender_.reset();
}

} // namespace uq
