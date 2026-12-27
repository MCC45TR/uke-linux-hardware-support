// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include <QUrl>
#include "sensor-snapshot.hpp"
#include "helper-process.hpp"
#include "usb-protection-status.hpp"
#include "native.hpp"
#include <KLocalizedString>
#include <QCoreApplication>
#include <QGuiApplication>
#include <memory>
#include <utility>
#include <QFile>
#include <QJsonArray>
#include <QStandardPaths>

namespace uq {

void Settings::refreshMotion() { requestMotion({}, false); }

void Settings::setMotion(const QString &key, bool on) {
  if (restricted_ || !motion_.value("ready").toBool() ||
      (key != "lift" && key != "hold" && key != "saver60")) return;
  requestMotion(key, on);
}

void Settings::requestMotion(const QString &key, bool on) {
  if (fixture_.enabled || !topic_ || (topic_->id != "sensors" && topic_->id != "display") || motion_.value("busy").toBool()) return;
  motion_.insert("busy", true);
  motion_.remove("error");
  auto *job = new HelperProcess(this);
  const auto finish = [this, job](bool ok) {
    job->deleteLater();
    const auto data = QJsonDocument::fromJson(job->output()).object();
    if (ok && data.value("saver60").isBool() && data.value("lift").isBool() && data.value("hold").isBool() && data.value("running").isBool()) {
      motion_ = data.toVariantMap();
      motion_.insert("ready", true);
      if ((data.value("lift").toBool() || data.value("hold").toBool()) && !data.value("running").toBool())
        motion_.insert("error", i18n("Screen gestures are paused. Check the sensor service."));
    } else {
      motion_.insert("error", topic_ && topic_->id == "display" ? i18n("Could not change the refresh rate setting.") : i18n("Could not access screen gesture settings."));
    }
    motion_.insert("busy", false);
    emit changed();
  };
  connect(job, &QProcess::finished, this, [finish](int code, QProcess::ExitStatus status) {
    finish(!code && status == QProcess::NormalExit);
  });
  connect(job, &QProcess::errorOccurred, this, [finish](QProcess::ProcessError error) {
    if (error == QProcess::FailedToStart) finish(false);
  });
  QStringList args{"--settings"};
  if (!key.isEmpty()) args << key << (on ? "on" : "off");
  job->run("/usr/libexec/uke-control-qt/motion-screen", args, 4096, key.isEmpty() ? 5000 : 0);
  emit changed();
}
namespace {
const QStringList sensorKeys = {
    "sar", "sar_sensor", "sar_algo", "pedometer", "device_orient", "tilt",
    "sig_motion", "persist_motion_detect", "persist_stationary_detect",
    "screen_down", "eqm", "amd", "device_mode", "gyro_rot_matrix"
};
}

QVariantMap Settings::sensorFeatures() const {
  return {{"entries", sensorEntries_}, {"busy", sensorBusy_}, {"error", sensorError_},
          {"snapshot", sensorSnapshotReady_}, {"samples", sensorSamples_}};
}

void Settings::refreshSensorFeatures() {
  if (fixture_.enabled || sensorBusy_ || !topic_ || topic_->id != "sensors") return;
  sensorError_.clear();
  sensorSnapshotReady_ = false;
  sensorSamples_.clear();
  requestSensorFeatures({}, false);
}

void Settings::setSensorFeature(const QString &name, bool enable) {
  if (fixture_.enabled || restricted_ || sensorBusy_ || !topic_ || topic_->id != "sensors" ||
      !sensorKeys.contains(name) || !sensorEntries_.contains(name)) return;
  const auto entry = sensorEntries_.value(name).toMap();
  if ((enable && !entry.value("ready").toBool()) || entry.value("enabled").toBool() == enable) return;
  sensorError_.clear();
  sensorSnapshotReady_ = false;
  sensorSamples_.clear();
  requestSensorFeatures(name, enable);
}

void Settings::readSensorSamples() {
  if (fixture_.enabled || restricted_ || sensorBusy_ || !topic_ || topic_->id != "sensors") return;
  bool requested = false;
  for (const auto &entry : std::as_const(sensorEntries_))
    requested |= entry.toMap().value("enabled").toBool();
  if (!requested) return;

  sensorBusy_ = true;
  sensorError_.clear();
  sensorSamples_.clear();
  sensorSnapshotReady_ = false;
  auto *job = new HelperProcess(this);
  const auto finish = [this, job, page = sensorPage_](bool ok) {
    job->deleteLater();
    if (page == sensorPage_ && topic_ && topic_->id == "sensors" && !restricted_) {
      const auto result = ok ? sensorSnapshot(job->output(), sensorEntries_) : std::nullopt;
      if (result) {
        sensorSamples_ = *result;
        sensorSnapshotReady_ = true;
      } else {
        sensorError_ = i18n("Could not read sensor reports. Refresh the switches and try again.");
      }
    }
    // A trigger may have fired while the authorization dialog was open.
    if (topic_ && topic_->id == "sensors") {
      requestSensorFeatures({}, false);
    } else {
      sensorBusy_ = false;
      emit changed();
    }
  };
  connect(job, &QProcess::finished, this, [finish](int code, QProcess::ExitStatus status) {
    finish(!code && status == QProcess::NormalExit);
  });
  connect(job, &QProcess::errorOccurred, this, [finish](QProcess::ProcessError error) {
    if (error == QProcess::FailedToStart) finish(false);
  });
  job->run("/usr/bin/pkexec", {"/usr/bin/ukectl", "sensors", "features", "samples", "--json"}, 256 * 1024);
  emit changed();
}

void Settings::requestSensorFeatures(const QString &name, bool enable) {
  sensorBusy_ = true;
  auto *job = new HelperProcess(this);
  const auto finish = [this, job, name](bool ok) {
    job->deleteLater();
    if (!name.isEmpty()) {
      if (!ok) sensorError_ = i18n("Sensor change was cancelled or could not be confirmed.");
      requestSensorFeatures({}, false);
      return;
    }
    QVariantMap entries;
    if (ok) {
      const auto data = QJsonDocument::fromJson(job->output()).object();
      auto rows = data.value("features").toArray();
      for (const auto &item : data.value("algorithms").toArray()) {
        if (item.toObject().value("name").toString() != "delta_angle") rows.append(item);
      }
      for (const auto &value : std::as_const(rows)) {
        const auto row = value.toObject();
        const auto key = row.value("name").toString();
        if (!sensorKeys.contains(key) || entries.contains(key) || !row.value("ready").isBool() ||
            !row.value("enabled").isBool() || !row.value("active").isBool()) {
          entries.clear();
          break;
        }
        entries.insert(key, row.toVariantMap());
      }
    }
    if (entries.isEmpty()) sensorError_ = i18n("Sensor switches require a compatible kernel and Uke Control.");
    if (sensorSnapshotReady_) {
      for (const auto &key : sensorKeys) {
        const auto before = sensorEntries_.value(key).toMap();
        const auto after = entries.value(key).toMap();
        if (before.value("enabled") != after.value("enabled") ||
            before.value("ready") != after.value("ready")) {
          sensorSamples_.clear();
          sensorSnapshotReady_ = false;
          sensorError_ = i18n("Sensor availability changed. Read the reports again.");
          break;
        }
      }
    }
    sensorEntries_ = entries;
    sensorBusy_ = false;
    emit changed();
  };
  connect(job, &QProcess::finished, this, [finish](int code, QProcess::ExitStatus status) {
    finish(!code && status == QProcess::NormalExit);
  });
  connect(job, &QProcess::errorOccurred, this, [finish](QProcess::ProcessError error) {
    if (error == QProcess::FailedToStart) finish(false);
  });
  const QString cli = QStringLiteral("/usr/bin/ukectl");
  if (name.isEmpty()) job->run(cli, {"sensors", "features", "--json"}, 256 * 1024, 10000);
  else job->run("/usr/bin/pkexec", {cli, "sensors", "features", name, enable ? "on" : "off", "--json"}, 0);
  emit changed();
}
QVariantMap Settings::usbProtection() const {
  return {{"known", usbProtectionBits_.size() == 2}, {"locked", usbProtectionBits_.startsWith('1')},
          {"chargeOnly", usbProtectionBits_.endsWith('1')}, {"busy", usbProtectionBusy_},
          {"running", usbProtectionRunning_}, {"error", usbProtectionError_}};
}

void Settings::loadUsbProtection() {
  if (!fixture_.enabled && !usbProtectionBusy_ && topic_ && topic_->id == "usb") {
    usbProtectionError_.clear();
    runUsbProtection({});
  }
}

void Settings::setUsbProtection(bool locked, bool chargeOnly) {
  if (fixture_.enabled || restricted_ || usbProtectionBusy_ || !topic_ || topic_->id != "usb" ||
      usbProtectionBits_.size() != 2) return;
  usbProtectionError_.clear();
  runUsbProtection(QString::number(int(locked)) + QString::number(int(chargeOnly)));
}

void Settings::runUsbProtection(const QString &next) {
  usbProtectionBusy_ = true;
  auto *job = new HelperProcess(QCoreApplication::instance());
  // The settings page may go away before the authorized operation finishes.
  connect(job, &QProcess::stateChanged, job, [job](QProcess::ProcessState state) {
    if (state == QProcess::NotRunning) job->deleteLater();
  });
  const auto finish = [this, job, next](int code) {
    if (!next.isEmpty()) {
      if (code == 75) usbProtectionError_ = i18n("Disconnect USB accessories and stop USB serial sessions before trying again.");
      else if (code == 76) usbProtectionError_ = i18n("USBGuard already manages device access.");
      else if (code) usbProtectionError_ = i18n("Could not change USB protection.");
      runUsbProtection({});
      return;
    }
    const auto status = usbProtectionStatus(job->output());
    usbProtectionBits_.clear();
    usbProtectionRunning_ = false;
    if (!code && status) {
      usbProtectionBits_ = status->bits;
      usbProtectionRunning_ = status->running;
      if (!usbProtectionRunning_) usbProtectionError_ = i18n("USB protection is not running.");
    } else usbProtectionError_ = i18n("USB protection is unavailable.");
    usbProtectionBusy_ = false;
    emit changed();
  };
  connect(job, &QProcess::finished, this, [finish](int code, QProcess::ExitStatus status) {
    finish(status == QProcess::NormalExit ? code : 1);
  });
  connect(job, &QProcess::errorOccurred, this, [finish](QProcess::ProcessError error) {
    if (error == QProcess::FailedToStart) finish(1);
  });
  const QString tool = QStringLiteral("/usr/libexec/uke-control-qt/usb-protection");
  if (next.isEmpty()) job->run(tool, {"status"}, 16, 5000);
  else job->run("/usr/bin/pkexec", {tool, "set", usbProtectionBits_, next}, 0);
  emit changed();
}

namespace {
QByteArray profileDataHome() {
  return QFile::encodeName(QStandardPaths::writableLocation(QStandardPaths::AppLocalDataLocation));
}

}
QVariantMap Settings::hardwarePolicies() const {
  const std::unique_ptr<char, decltype(&uke_qt_text_drop)> response(
      uke_qt_hardware_policies(fixture_.enabled), uke_qt_text_drop);
  auto result = response ? QJsonDocument::fromJson(QByteArray(response.get())).toVariant().toMap() : QVariantMap{};
  result["busy"] = hardwarePolicyJob_ != nullptr;
  result["error"] = hardwarePolicyError_;
  return result;
}

void Settings::setHardwarePolicy(const QString &kind, bool enabled) {
  if (fixture_.enabled || restricted_ || hardwarePolicyJob_ || !topic_)
    return;
  const bool dsc = kind == "dsc" && topic_->id == "display";
  const bool cpu = kind == "cpu" && topic_->id == "cpu";
  if (!dsc && !cpu)
    return;
  const auto launch = uke_qt_hardware_policy_start(dsc, enabled);
  if (!launch.admitted)
    return;
  hardwarePolicyJob_.reset(launch.job);
  hardwarePolicyError_.clear();
  watchSettingJob(hardwarePolicyJob_, hardwarePolicyNotifier_, [this](UkeQtSettingOutcome outcome) {
    if (outcome != UkeQtSettingConfirmed)
      hardwarePolicyError_ = i18n("The hardware preference could not be saved.");
    emit changed();
  });
  emit changed();
}

QVariantMap Settings::notificationLed() const {
  const auto document = QJsonDocument(data_.value("led.status")).toJson(QJsonDocument::Compact);
  const auto view = uke_qt_led_view(document.constData(), errors_.contains("led.status"));
  return {{"available", view.available}, {"testing", led_.testing},
          {"rule", ledRule_}, {"ruleBusy", ledRuleBusy_}, {"ruleError", ledRuleError_},
          {"settling", led_.pending || led_.queued.kind != UkeQtLedIdle},
          {"camera", view.camera}, {"battery", view.battery}, {"error", ledError_}};
}
void Settings::loadLedRule() {
  runLedRule({"status"});
}

void Settings::saveLedRule(bool enabled, const QString &pattern, const QString &color, int level, int seconds) {
  if (restricted_ || ledRule_.isEmpty() || (enabled && !notificationLed().value("available").toBool()))
    return;
  runLedRule({"set", enabled ? "on" : "off", pattern, color, QString::number(level), QString::number(seconds)});
}

void Settings::previewLedRule() {
  if (!restricted_ && notificationLed().value("available").toBool() && !led_.testing)
    runLedRule({"preview"});
}

void Settings::runLedRule(const QStringList &arguments) {
  if (fixture_.enabled || ledRuleBusy_ || !topic_ || topic_->id != "led")
    return;
  ledRuleBusy_ = true;
  ledRuleError_.clear();
  // Let an in-flight save finish even if the user changes the settings page.
  auto *job = new HelperProcess(QCoreApplication::instance());
  const auto finish = [this, job, preview = arguments.first() == "preview"](bool success) {
    const auto rule = QJsonDocument::fromJson(job->output()).toVariant().toMap();
    if (success && rule.contains("enabled") && rule.contains("pattern") && rule.contains("color")
        && rule.contains("level") && rule.contains("seconds")) {
      ledRule_ = rule;
    } else {
      ledRuleError_ = preview ? i18n("The light is busy or unavailable.")
                              : i18n("Could not load or apply the notification light settings.");
    }
    ledRuleBusy_ = false;
    emit changed();
  };
  connect(job, &QProcess::finished, this, [finish](int code, QProcess::ExitStatus status) {
    finish(code == 0 && status == QProcess::NormalExit);
  });
  connect(job, &QProcess::errorOccurred, this, [finish](QProcess::ProcessError error) {
    if (error == QProcess::FailedToStart) finish(false);
  });
  connect(job, &QProcess::finished, job, &QObject::deleteLater);
  connect(job, &QProcess::errorOccurred, job, [job](QProcess::ProcessError error) {
    if (error == QProcess::FailedToStart) job->deleteLater();
  });
  job->run("/usr/bin/ukectl", QStringList{"led", "notifications"} + arguments, 64 * 1024);
  emit changed();
}
void Settings::previewLed(const QColor &color,int percent) {
  if (fixture_.enabled || restricted_ || !topic_ || topic_->id!="led" || !color.isValid() ||
      !notificationLed().value("available").toBool())
    return;
  if (uke_qt_led_preview(&led_, color.rgb() & 0x00ffffffu, percent)) sendLed();
}
void Settings::stopLedPreview() {
  if (uke_qt_led_automatic(&led_)) sendLed();
}
void Settings::sendLed() {
  const auto command = uke_qt_led_next(&led_);
  if (command.kind == UkeQtLedIdle) return;
  ledJob_.reset(uke_qt_led_start(command));
  if (!ledJob_) {
    finishLed(nullptr);
    return;
  }
  ledNotifier_ = std::make_unique<QSocketNotifier>(uke_qt_led_fd(ledJob_.get()), QSocketNotifier::Read, this);
  connect(ledNotifier_.get(), &QSocketNotifier::activated, this, [this] {
    const auto reply = uke_qt_led_take(ledJob_.get());
    if (!reply.ready)
      return;
    const std::unique_ptr<char, decltype(&uke_qt_text_drop)> report(reply.report, uke_qt_text_drop);
    auto *notifier = ledNotifier_.release();
    notifier->setEnabled(false);
    notifier->disconnect(this);
    notifier->deleteLater();
    ledJob_.reset();
    finishLed(report.get());
  });
}

void Settings::finishLed(const char *report) {
  if (report) {
    data_["led.status"] = QJsonDocument::fromJson(QByteArray(report)).object();
    ledError_.clear();
  } else {
    ledError_ = i18n("The notification light did not confirm the change.");
  }
  uke_qt_led_complete(&led_, report != nullptr);
  sendLed();
  emit changed();
}
QVariantMap Settings::infrared() const {
  return {{"available", !fixture_.enabled && uke_qt_infrared_available()},
          {"busy", infraredJob_ != nullptr}, {"message", irMessage_}, {"error", irFailed_}};
}
void Settings::sendInfrared(const QString &code) {
  if (fixture_.enabled || restricted_ || infraredJob_ || !topic_ || topic_->id != "infrared")
    return;
  const auto bytes = code.toUtf8();
  const auto launch = uke_qt_infrared_start(reinterpret_cast<const std::uint8_t *>(bytes.constData()), bytes.size());
  if (!launch.admitted)
    return;
  infraredJob_.reset(launch.job);
  irMessage_.clear();
  irFailed_ = false;
  watchSettingJob(infraredJob_, infraredNotifier_, [this](UkeQtSettingOutcome outcome) {
    irFailed_ = outcome != UkeQtSettingConfirmed;
    irMessage_ = irFailed_ ? i18n("The transmitter could not send the signal in this session.")
                           : i18n("Signal sent. Check the target device.");
    emit changed();
  });
  emit changed();
}
void Settings::watchDisplayOverlay() {
  if (fixture_.enabled || overlayTask_ || !QGuiApplication::platformName().startsWith("wayland"))
    return;
  const auto executable = QFile::encodeName(QCoreApplication::applicationFilePath());
  overlayTask_.reset(uke_qt_overlay_start(executable.constData()));
  if (!overlayTask_)
    return;
  overlayNotifier_ = std::make_unique<QSocketNotifier>(uke_qt_overlay_fd(overlayTask_.get()), QSocketNotifier::Read, this);
  connect(overlayNotifier_.get(), &QSocketNotifier::activated, this, [this] {
    const auto updated = uke_qt_overlay_take(overlayTask_.get());
    if (!updated.ready)
      return;
    overlayView_ = updated;
    if (updated.notice == UkeQtOverlayLaunchFailed)
      displayMessage_ = i18n("The display overlay could not start.");
    else if (updated.notice == UkeQtOverlayChangeFailed)
      displayMessage_ = i18n("KWin could not change the display overlay in this session.");
    emit changed();
  });
}

void Settings::stopDisplayOverlayWatch() {
  if (auto *notifier = overlayNotifier_.release()) {
    notifier->setEnabled(false);
    notifier->disconnect(this);
    notifier->deleteLater();
  }
  overlayTask_.reset();
  overlayView_ = {};
}

void Settings::setDisplayOverlay(bool enabled) {
  if (fixture_.enabled || restricted_ || !overlayTask_ || overlayView_.pending ||
      !topic_ || topic_->id != "display" || !overlayView_.available || enabled == overlayView_.active)
    return;
  displayMessage_.clear();
  overlayView_.pending = true;
  uke_qt_overlay_request(overlayTask_.get(), enabled);
  emit changed();
}

QVariantMap Settings::displayResources() const {
  const QString id="kernel.display-resources";
  const auto data=data_.value(id);
  return {{"read",data_.contains(id)},{"available",data.value("available").toBool() && !errors_.contains(id)},
          {"resources",data.value("resources").toArray().toVariantList()}};
}

void Settings::readDisplayResources() {
  if (uke_qt_settings_reads_display(reads_.get(), fixture_.enabled, restricted_, topic_ && topic_->id == "display"))
    next();
}

bool Settings::findMiracast() {
  if (fixture_.enabled || restricted_ || !topic_ || topic_->id != "display")
    return false;
  miracast_.start();
  return true;
}

bool Settings::startAndroidAuto() {
  return !fixture_.enabled && !restricted_ && topic_ && topic_->id == "display" && miracast_.startAndroidAuto();
}

bool Settings::findMiracastSources(bool visible) {
  if (fixture_.enabled || restricted_ || !topic_ || topic_->id != "display")
    return false;
  miracast_.start(true, visible);
  return true;
}

bool Settings::sendMiracastFile(const QString &receiver, const QUrl &file) {
  if (fixture_.enabled || restricted_ || !topic_ || topic_->id != "display" ||
      !file.isLocalFile() || !file.host().isEmpty())
    return false;
  return miracast_.connectReceiver(receiver, "file", file.toLocalFile());
}

bool Settings::connectMiracast(const QString &receiver, const QString &mode) {
  if (fixture_.enabled || restricted_ || !topic_ || topic_->id != "display")
    return false;
  return miracast_.connectReceiver(receiver, mode);
}

QVariantMap Settings::desktopDisplay() const {
  const auto data=data_.value("desktop.plasma");
  const bool wayland=!fixture_.enabled && QGuiApplication::platformName().startsWith("wayland");
  const auto wetTouch=fixture_.enabled ? -1 : uke_qt_wet_touch_filter_value();
  const auto connector = data.value("output").toString().toUtf8();
  const auto offered = wayland ? uke_qt_display_profiles(
      reinterpret_cast<const std::uint8_t *>(connector.constData()), connector.size()) : 0;
  const auto balance = offered ? uke_qt_display_white_balance() : -1;
  QVariantList profiles;
  if (offered & UkeQtHasEdid)
    profiles<<QVariantMap{{"id","edid"},{"title",i18n("Built-in display profile (EDID)")}};
  if (offered & UkeQtHasSrgb)
    profiles<<QVariantMap{{"id","factory-srgb"},{"title",i18n("Factory sRGB · D65")}};
  if (offered & UkeQtHasP3)
    profiles<<QVariantMap{{"id","factory-p3"},{"title",i18n("Factory Display P3 · D65")}};
  return {{"brightness",data.value("automatic_brightness").toVariant()},
          {"rotation",data.value("rotation").toVariant()},
          {"rotationPolicy",data.value("rotation_policy").toString()},
          {"tabletRotationSupported",data.value("tablet_rotation_supported").toBool()},
          {"manualBrightness", brightness_},
          {"output",data.value("output").toVariant()},
          {"available",data.value("schema").toString()=="org.uke.control.plasma.v1" &&
                       data.value("output").isString() && !errors_.contains("desktop.plasma")},
          {"overlayAvailable",overlayView_.available},{"overlayActive",overlayView_.active},{"overlayPending",overlayView_.pending},
          {"ambientProfiles",profiles},{"ambientProfile",displayProfile_},{"ambientReading",displayProfileProbe_!=nullptr},
          {"whiteBalanceAvailable",balance >= 0},{"whiteBalanceRed",balance & 255},
          {"whiteBalanceBlue",(balance >> 8) & 255},{"whiteBalanceStrength",(balance >> 16) & 255},
          {"whiteBalanceAutomatic",balance >= 0 && (balance & (1 << 24)) != 0},
          {"wetTouchAvailable",wetTouch>=0},{"wetTouchEnabled",wetTouch==1},
          {"liveVrr",!fixture_.enabled && uke_qt_display_live_vrr()},
          {"busy",displayJob_!=nullptr},{"message",displayMessage_},{"error",displayFailed_}};
}
void Settings::readDisplayProfile(const QString &expected) {
  if (fixture_.enabled || displayProfileProbe_ || displayJob_)
    return;
  if (desktopDisplay().value("ambientProfiles").toList().isEmpty()) {
    if (!expected.isEmpty())
      finishDisplayProfile(UkeQtDisplayUnknown, expected);
    return;
  }
  const auto connector = data_.value("desktop.plasma").value("output").toString().toUtf8();
  const auto home = profileDataHome();
  displayProfileProbe_.reset(uke_qt_display_probe_start(
      reinterpret_cast<const std::uint8_t *>(connector.constData()), connector.size(), home.constData()));
  if (!displayProfileProbe_) {
    finishDisplayProfile(UkeQtDisplayUnknown, expected);
    return;
  }
  displayProfileNotifier_ = std::make_unique<QSocketNotifier>(
      uke_qt_display_probe_fd(displayProfileProbe_.get()), QSocketNotifier::Read, this);
  connect(displayProfileNotifier_.get(), &QSocketNotifier::activated, this, [this, expected] {
    const auto result = uke_qt_display_probe_take(displayProfileProbe_.get());
    if (result == UkeQtDisplayPending)
      return;
    auto *notifier = displayProfileNotifier_.release();
    notifier->setEnabled(false);
    notifier->disconnect(this);
    notifier->deleteLater();
    displayProfileProbe_.reset();
    finishDisplayProfile(result, expected);
  });
  emit changed();
}

void Settings::finishDisplayProfile(UkeQtDisplayProfileResult result, const QString &expected) {
  switch (result) {
  case UkeQtDisplayEdid: displayProfile_ = QStringLiteral("edid"); break;
  case UkeQtDisplaySrgb: displayProfile_ = QStringLiteral("factory-srgb"); break;
  case UkeQtDisplayP3: displayProfile_ = QStringLiteral("factory-p3"); break;
  default: displayProfile_.clear(); break;
  }
  if (!expected.isEmpty()) {
    displayFailed_ = displayProfile_ != expected;
    displayMessage_ = displayFailed_ ? i18n("Plasma did not confirm the selected display profile.")
                                    : i18n("Display profile applied.");
  }
  emit changed();
}

void Settings::setDisplayPreference(const QString &id, const QString &value) {
  const bool wetTouch = id == "touch.wet-filter";
  const bool colour = id == "display.ambient-color";
  const bool whiteBalance = id == "display.white-balance";
  if (fixture_.enabled || restricted_ || displayJob_ || !topic_ || topic_->id != "display")
    return;
  UkeQtSettingLaunch launch{};
  if (wetTouch) {
    if ((value != "0" && value != "1") || uke_qt_wet_touch_filter_value() < 0)
      return;
    launch = uke_qt_display_wet_touch_start(value == "1");
  } else if (whiteBalance) {
    if (!desktopDisplay().value("whiteBalanceAvailable").toBool())
      return;
    const auto setting = value.toUtf8();
    launch = uke_qt_display_white_balance_start(
        reinterpret_cast<const std::uint8_t *>(setting.constData()), setting.size());
  } else if (colour) {
    if (displayProfileProbe_ || !QGuiApplication::platformName().startsWith("wayland"))
      return;
    const auto connector = data_.value("desktop.plasma").value("output").toString().toUtf8();
    const auto profile = value.toUtf8(), home = profileDataHome();
    launch = uke_qt_display_apply_profile(
        reinterpret_cast<const std::uint8_t *>(connector.constData()), connector.size(),
        reinterpret_cast<const std::uint8_t *>(profile.constData()), profile.size(), home.constData());
  } else {
    const auto display = desktopDisplay();
    if (!display.value("available").toBool() ||
        (id == "desktop.rotation" && value == "tablet" && !display.value("tabletRotationSupported").toBool()))
      return;
    const auto name = id.toUtf8(), setting = value.toUtf8();
    launch = uke_qt_desktop_preference_start(
        reinterpret_cast<const std::uint8_t *>(name.constData()), name.size(),
        reinterpret_cast<const std::uint8_t *>(setting.constData()), setting.size());
  }
  if (!launch.admitted)
    return;
  displayJob_.reset(launch.job);
  displayMessage_.clear();
  displayFailed_ = false;
  watchSettingJob(displayJob_, displayNotifier_, [this, colour, value, wetTouch](UkeQtSettingOutcome outcome) {
    const bool ok = outcome == UkeQtSettingConfirmed;
    displayFailed_ = !ok;
    if (outcome == UkeQtSettingProfileUnavailable)
      displayMessage_ = i18n("The fitted panel’s factory profile could not be opened.");
    else if (!ok)
      displayMessage_ = wetTouch ? i18n("The wet touch filter could not be changed.")
                                 : i18n("The desktop could not apply this preference.");
    if (colour && ok) readDisplayProfile(value);
    else if (!colour && topic_ && topic_->id == "display") refresh();
    else emit changed();
  });
  emit changed();
}
void Settings::readScreenBrightness() {
  if (fixture_.enabled || brightnessTask_)
    return;
  brightnessTask_.reset(uke_qt_brightness_start());
  if (!brightnessTask_)
    return;
  brightnessNotifier_ = std::make_unique<QSocketNotifier>(uke_qt_brightness_fd(brightnessTask_.get()), QSocketNotifier::Read, this);
  connect(brightnessNotifier_.get(), &QSocketNotifier::activated, this, [this] {
    const auto event = uke_qt_brightness_take(brightnessTask_.get());
    if (event.kind == UkeQtBrightnessPending)
      return;
    if (event.kind == UkeQtBrightnessState) {
      brightness_ = event.percent;
      brightnessRevision_ = event.revision;
    } else {
      displayFailed_ = true;
      displayMessage_ = i18n("The desktop could not apply this preference.");
    }
    emit changed();
  });
}
void Settings::stopScreenBrightness() {
  if (auto *notifier = brightnessNotifier_.release()) {
    notifier->setEnabled(false);
    notifier->disconnect(this);
    notifier->deleteLater();
  }
  brightnessTask_.reset();
  brightnessRevision_ = 0;
  brightness_ = -1;
}
void Settings::setScreenBrightness(int percent) {
  if (fixture_.enabled || restricted_ || !topic_ || topic_->id != "display" || !brightnessTask_ || brightness_ < 0)
    return;
  uke_qt_brightness_set(brightnessTask_.get(), brightnessRevision_, percent);
}
}
