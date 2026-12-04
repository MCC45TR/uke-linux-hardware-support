// SPDX-License-Identifier: MIT
#include "waydroid-manager.hpp"
#include "native.hpp"
#include <KLocalizedString>
#include <QDesktopServices>
#include <memory>
#include <utility>

namespace uq {
namespace {
using RustText = std::unique_ptr<char, decltype(&uke_qt_text_drop)>;
}
WaydroidManager::WaydroidManager(const Fixture &fixture, bool readOnly, QObject *parent)
    : QObject(parent), simulation_(fixture.enabled), readOnly_(readOnly),
      fixture_(fixture.results.value("waydroid.installer").toObject()) {
  state_ = {{"ready", false}, {"busy", false}, {"initialized", false}, {"phase", "idle"}, {"progress", -1}};
}
WaydroidManager::~WaydroidManager() {
  googleId_.fill(QChar('\0'));
}
bool WaydroidManager::send(UkeQtWaydroidOperation operation) {
  if (!runner_) {
    runner_.reset(uke_qt_waydroid_runner_new());
    if (!runner_) return false;
    notifier_ = std::make_unique<QSocketNotifier>(uke_qt_waydroid_runner_fd(runner_.get()), QSocketNotifier::Read);
    connect(notifier_.get(), &QSocketNotifier::activated, this, [this] { receive(); });
  }
  return uke_qt_waydroid_runner_send(runner_.get(), operation);
}
void WaydroidManager::open() {
  watching_ = true;
  if (simulation_) refresh();
  else if (!send(UkeQtWaydroidOpen)) showError("status-unavailable");
}
void WaydroidManager::close() {
  watching_ = false;
  currentRequestView_ = false;
  if (runner_) uke_qt_waydroid_runner_send(runner_.get(), UkeQtWaydroidClose);
  googleId_.fill(QChar('\0')); googleId_.clear();
  // The system service owns installation. Closing this view cannot stop DNF.
  emit changed();
}
void WaydroidManager::refresh() {
  if (simulation_) {
    const auto data = QJsonDocument(fixture_.isEmpty() ? state_ : fixture_).toJson();
    updateState(uke_qt_waydroid_status(reinterpret_cast<const std::uint8_t *>(data.constData()), data.size(), true));
  } else if (!send(UkeQtWaydroidRefresh)) {
    showError("status-unavailable");
  }
}
void WaydroidManager::receive() {
  for (;;) {
    const auto event = uke_qt_waydroid_runner_take(runner_.get());
    if (event.kind == UkeQtWaydroidNoEvent) return;
    if (event.kind == UkeQtWaydroidStatusEvent) {
      updateState(event.status);
    } else if (event.kind == UkeQtWaydroidRequestEvent) {
      authorizing_ = false;
      const bool showId = std::exchange(currentRequestView_, false);
      const RustText error(event.request.error, uke_qt_text_drop), id(event.request.googleId, uke_qt_text_drop);
      if (error) showError(QString::fromUtf8(error.get()));
      else if (id && event.showId && showId) googleId_ = QString::fromUtf8(id.get());
      emit changed();
    } else if (event.kind == UkeQtWaydroidLaunchFailure) {
      showError("launch-failed");
    }
  }
}
void WaydroidManager::updateState(UkeQtWaydroidStatus status) {
  const RustText document(status.document, uke_qt_text_drop), error(status.error, uke_qt_text_drop);
  if (document) {
    state_ = QJsonDocument::fromJson(QByteArray(document.get())).object();
    workerBusy_ = status.busy;
    launchReady_ = status.launchReady;
    googleReady_ = status.googleReady;
  }
  if (error) showError(QString::fromUtf8(error.get()));
  if (!document) return;
  emit changed();
}
bool WaydroidManager::request(UkeQtWaydroidOperation operation) {
  message_.clear();
  if (!send(operation)) { showError("request-failed"); return false; }
  authorizing_ = true;
  currentRequestView_ = watching_;
  emit changed();
  return true;
}
bool WaydroidManager::install(const QString &variant) {
  if (blocked() || busy()) return false;
  const auto existing = state_.value("variant").toString().toUtf8();
  const auto requested = variant.toUtf8();
  const auto edition = uke_qt_waydroid_check_edition(
      reinterpret_cast<const std::uint8_t *>(existing.constData()), existing.size(),
      reinterpret_cast<const std::uint8_t *>(requested.constData()), requested.size());
  if (edition != UkeQtWaydroidAllowed) {
    if (edition == UkeQtWaydroidConflict) showError("variant-conflict");
    return false;
  }
  return request(variant == "GAPPS" ? UkeQtWaydroidInstallGapps : UkeQtWaydroidInstallVanilla);
}
bool WaydroidManager::launch() {
  if (blocked() || busy() || !launchReady_) return false;
  if (!send(UkeQtWaydroidLaunch)) { showError("launch-failed"); return false; }
  return true;
}
bool WaydroidManager::readGoogleId() {
  if (blocked() || busy() || !googleReady_) return false;
  return request(UkeQtWaydroidGoogleId);
}
bool WaydroidManager::openGoogleRegistration() {
  return !blocked() && !googleId_.isEmpty() && QDesktopServices::openUrl(QUrl("https://www.google.com/android/uncertified"));
}
QString WaydroidManager::phaseText() const {
  if (authorizing()) return i18n("Waiting for administrator authorization…");
  const auto phase = state_.value("phase").toString();
  if (phase == "ready") return i18n("Waydroid is ready");
  if (phase == "starting") return i18n("Starting installation…");
  if (phase == "packages") return i18n("Installing required packages…");
  if (phase == "images") return i18n("Downloading and verifying Android…");
  if (phase == "configure") return i18n("Preparing graphics and application windows…");
  if (phase == "service") return i18n("Enabling Waydroid…");
  if (phase == "failed") return i18n("Installation needs attention");
  return i18n("Install Android applications on this device");
}
void WaydroidManager::showError(const QString &code) {
  if (code == "variant-conflict") message_ = i18n("A different Android edition is already installed. Your applications and data have been kept. Use the existing installation.");
  else if (code == "custom-installation") message_ = i18n("An existing custom Android installation needs its original setup tools. Its settings and user data have been kept.");
  else if (code == "system-update-required") message_ = i18n("Update the system and restart it before installing Waydroid.");
  else if (code == "insufficient-space") message_ = i18n("At least 6 GiB of free storage is required to download and prepare Android.");
  else if (code == "authorization-cancelled") message_ = i18n("Installation was not authorized. You can try again.");
  else if (code == "installer-busy") message_ = i18n("A Waydroid installation is already running. Its progress will appear here.");
  else if (code == "google-id-unavailable") message_ = i18n("Open Waydroid first and wait for Android to start, then read the Google registration identifier again.");
  else if (code == "status-unavailable") message_ = i18n("Waydroid installation status is unavailable. Check that the installer package is installed.");
  else if (code == "packages-failed") message_ = i18n("Required packages could not be installed. Check your network connection and try again.");
  else if (code == "images-failed" || code == "images-incomplete") message_ = i18n("Android could not be downloaded or verified. Check your connection and try again. Existing user data has been kept.");
  else if (code == "launch-failed") message_ = i18n("Waydroid could not be opened. Try again after checking its installation.");
  else message_ = i18n("Waydroid could not be prepared. Your existing data has been kept. Try the installation again.");
  emit changed();
}
}
