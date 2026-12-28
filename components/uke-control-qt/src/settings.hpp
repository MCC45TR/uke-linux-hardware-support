// SPDX-License-Identifier: MIT
#pragma once
#include "model-data.hpp"
#include <QByteArray>
#include <QFutureWatcher>
#include <QProcess>
#include <QTimer>
#include <QColor>
#include <functional>
#include <QSocketNotifier>
#include "nfc-reader.hpp"
#include "audio-outputs.hpp"
#include "audio-priorities.hpp"
#include "charge-telemetry.hpp"
#include "kernel-manager.hpp"
#include "local-ai-session.hpp"
#include "hdr-conversion.hpp"
#include "immersive-media.hpp"
#include "pressure-task.hpp"
#include "fex-shortcut.hpp"
#include "miracast-discovery.hpp"
#include "usb-session.hpp"
#include "boot-selector-settings.hpp"
#include "splash-settings.hpp"
class QNetworkAccessManager;
class QNetworkReply;

namespace uq {
class TorchEvents;
struct Topic {
  QString id, title, subtitle, icon;
  int area;
  QStringList reads, changes;
};
const QList<Topic> &settingTopics();
QVariantMap topicMap(const Topic &topic);
QVariantList informationRows(const QString &id, const QJsonObject &data);
QVariantList kernelInformationSections(const QString &id, const QJsonObject &data, bool showWired = true);
QVariantMap normaliseHistory(const QVariantList &records, qint64 start, qint64 end);
QByteArray readDiagnosticResult(const QStringList &arguments);
class Settings : public QObject {
  Q_OBJECT
    Q_PROPERTY(QObject *usbSession READ usbSession CONSTANT)
    UsbSessionModel usbSession_;

  Q_PROPERTY(QVariantMap topic READ topic NOTIFY changed)
  Q_PROPERTY(QVariantList information READ information NOTIFY changed)
  Q_PROPERTY(QVariantMap history READ history NOTIFY historyChanged)
  Q_PROPERTY(QVariantMap bootReport READ bootReport NOTIFY changed)
  Q_PROPERTY(QObject* bootSelector READ bootSelector CONSTANT)
  Q_PROPERTY(QObject* splash READ splash CONSTANT)
  Q_PROPERTY(QObject* chargeTelemetry READ chargeTelemetry CONSTANT)
  Q_PROPERTY(QObject* audioOutputs READ audioOutputs CONSTANT)
  Q_PROPERTY(QObject* audioPriorities READ audioPriorities CONSTANT)
  Q_PROPERTY(QObject* localAi READ localAi CONSTANT)
  Q_PROPERTY(QObject* hdrConversion READ hdrConversion CONSTANT)
  Q_PROPERTY(QObject* immersiveMedia READ immersiveMedia CONSTANT)
  Q_PROPERTY(QObject* pressureTask READ pressureTask CONSTANT)
  Q_PROPERTY(bool chargeMiFc2Unavailable READ chargeMiFc2Unavailable NOTIFY changed)
  Q_PROPERTY(QStringList supportedChargeProtocols READ supportedChargeProtocols NOTIFY changed)
  Q_PROPERTY(QVariantMap chargingThresholds READ chargingThresholds NOTIFY changed)
  Q_PROPERTY(QVariantMap chargingThresholdLimits READ chargingThresholdLimits CONSTANT)
  Q_PROPERTY(QVariantMap nightChargingSchedule READ nightChargingSchedule NOTIFY changed)
  Q_PROPERTY(QVariantMap flashlight READ flashlight NOTIFY changed)
  Q_PROPERTY(QVariantMap notificationLed READ notificationLed NOTIFY changed)
  Q_PROPERTY(QVariantMap infrared READ infrared NOTIFY changed)
  Q_PROPERTY(QVariantMap displayResources READ displayResources NOTIFY changed)
  Q_PROPERTY(QVariantMap desktopDisplay READ desktopDisplay NOTIFY changed)
  Q_PROPERTY(QVariantMap videoRefresh READ videoRefresh NOTIFY videoRefreshChanged)
  Q_PROPERTY(QVariantMap storageCopy READ storageCopy NOTIFY storageCopyChanged)
  Q_PROPERTY(QObject* miracast READ miracast CONSTANT)
  Q_PROPERTY(QVariantMap hardwarePolicies READ hardwarePolicies NOTIFY changed)
  Q_PROPERTY(QVariantMap usbProtection READ usbProtection NOTIFY changed)
  Q_PROPERTY(QVariantMap screenMotion READ screenMotion NOTIFY changed)
  Q_PROPERTY(QVariantMap sensorFeatures READ sensorFeatures NOTIFY changed)
  Q_PROPERTY(QVariantMap changelog READ changelog NOTIFY changelogChanged)
  Q_PROPERTY(QVariantMap systemErrors READ systemErrors NOTIFY systemErrorsChanged)
  Q_PROPERTY(QVariantMap bootEvents READ bootEvents NOTIFY bootEventsChanged)
  Q_PROPERTY(QVariantMap packageOperation READ packageOperation NOTIFY changed)
  Q_PROPERTY(QVariantList deviceInformation READ deviceInformation NOTIFY deviceInformationChanged)
  Q_PROPERTY(bool deviceInventoryLoading READ deviceInventoryLoading NOTIFY deviceInformationChanged)
  Q_PROPERTY(QVariantMap displayLink READ displayLink NOTIFY changed)
  Q_PROPERTY(QVariantMap displayPlan READ displayPlan NOTIFY changed)
  Q_PROPERTY(QVariantList linuxPartitions READ linuxPartitions NOTIFY changed)
  Q_PROPERTY(QVariantMap diskEncryption READ diskEncryption NOTIFY changed)
  Q_PROPERTY(QVariantMap ufsEvents READ ufsEvents NOTIFY ufsEventsChanged)
  Q_PROPERTY(QVariantMap runtimePower READ runtimePower NOTIFY runtimePowerChanged)
  Q_PROPERTY(QVariantMap localReport READ localReport NOTIFY localReportChanged)
  Q_PROPERTY(QVariantMap shaderShortcut READ shaderShortcut NOTIFY shaderShortcutChanged)
  Q_PROPERTY(QVariantMap shaderFlatpaks READ shaderFlatpaks NOTIFY shaderFlatpaksChanged)
  Q_PROPERTY(QVariantMap flatpakColdLaunch READ flatpakColdLaunch NOTIFY flatpakColdLaunchChanged)
  Q_PROPERTY(QVariantMap thpShortcut READ thpShortcut NOTIFY thpShortcutChanged)
  Q_PROPERTY(QVariantMap cpuBoostShortcut READ cpuBoostShortcut NOTIFY cpuBoostShortcutChanged)
  Q_PROPERTY(QVariantMap fexShortcut READ fexShortcut NOTIFY fexShortcutChanged)
  Q_PROPERTY(bool fexAvailable READ hasFex CONSTANT)
  Q_PROPERTY(bool fexVulkanAvailable READ hasFexVulkan CONSTANT)
  Q_PROPERTY(QVariantMap shaderRetention READ shaderRetention NOTIFY shaderRetentionChanged)
  Q_PROPERTY(QVariantMap kwinFallback READ kwinFallback NOTIFY kwinFallbackChanged)
  Q_PROPERTY(QVariantMap remoteDesktop READ remoteDesktop NOTIFY remoteDesktopChanged)
  Q_PROPERTY(QVariantMap faceUnlock READ faceUnlock NOTIFY faceUnlockChanged)
  Q_PROPERTY(QVariantMap updateChannel READ updateChannel NOTIFY changed)
  Q_PROPERTY(bool busy READ busy NOTIFY changed)
  Q_PROPERTY(QString notice READ notice NOTIFY changed)
  Q_PROPERTY(QString updated READ updated NOTIFY changed)
  Q_PROPERTY(QObject* nfc READ nfc CONSTANT)
  Q_PROPERTY(QVariantMap usbPolicy READ usbPolicy NOTIFY changed)
  Q_PROPERTY(QVariantMap usbDeveloper READ usbDeveloper NOTIFY changed)
  Q_PROPERTY(QObject* manager READ manager CONSTANT)
  Fixture fixture_;
  bool restricted_ = false;
  BootSelectorSettings bootSelector_{fixture_.enabled, restricted_};
  SplashSettings splash_{fixture_.enabled, restricted_};
  const Topic *topic_ = nullptr;
  QMap<QString, QJsonObject> data_;
  QVariantList storagePartitions_;
  bool diskBusy_ = false;
  QString diskResult_;
  QMap<QString, QString> errors_, stamps_;
  QString displayPlanAction_;
  QVariantList displayPlanConnectors_;
  struct DisplayPlanScenario {
    QVariantList excluded;
    QJsonObject result;
    bool pending = false;
  } displayPlanScenario_;
  QFutureWatcher<QJsonObject> displayPlanScenarioJob_;
  std::uint64_t displayPlanScenarioSerial_ = 0;
  std::unique_ptr<UkeQtSettingsReads, decltype(&uke_qt_settings_reads_drop)> reads_{
      uke_qt_settings_reads_new(), uke_qt_settings_reads_drop};
  QString currentRead() const { return QString::fromUtf8(uke_qt_settings_reads_current(reads_.get())); }
  QString notice_, updated_;
  QProcess videoRefreshJob_;
  QString videoRefreshError_;
  enum class StorageTransfer { Copy, Archive };
  StorageTransfer storageTransfer_ = StorageTransfer::Copy;
  void startStorageTransfer(const QString &source, const QString &destination, int level, StorageTransfer transfer);
  QProcess storageCopyJob_;
  QByteArray storageCopyError_;
  QString storageCopyMessage_;
  bool storageCopyCancelled_ = false;
  std::unique_ptr<Query> query_;
  QTimer simulated_;
  QVariantMap history_;
  std::unique_ptr<UkeQtBatteryHistory, decltype(&uke_qt_battery_history_drop)> historyRead_{
      nullptr, uke_qt_battery_history_drop};
  std::unique_ptr<QSocketNotifier> historyNotifier_;
  AudioOutputs audioOutputs_;
  AudioPriorities audioPriorities_;
  LocalAiSession localAi_;
  HdrConversion hdrConversion_;
  ImmersiveMedia immersiveMedia_;
  PressureTask pressureTask_;
  NfcReader nfc_;
  ChargeTelemetry chargeTelemetry_;
  QString wiredChargingSource_;
  QString pdSourceAtRead_;
  QString pdContractSource_;
  QString pumpObservationSource_;
  KernelManager manager_;
  MiracastDiscovery miracast_;
  std::unique_ptr<UkeQtKernelRead, decltype(&uke_qt_kernel_read_drop)> kernelRead_{nullptr, uke_qt_kernel_read_drop};
  std::unique_ptr<QSocketNotifier> kernelNotifier_;
  std::unique_ptr<UkeQtFlashlightJob, decltype(&uke_qt_flashlight_drop)> flashlightJob_{nullptr, uke_qt_flashlight_drop};
  std::unique_ptr<QSocketNotifier> flashlightNotifier_;
  QString flashlightError_;
  std::unique_ptr<TorchEvents> torchEvents_;
  QTimer torchUpdate_;
  bool torchDirty_ = false, torchWriteStale_ = false;
  void invalidateFlashlight(bool present);
  void requestFlashlight(bool brightness, std::uint32_t value);
  void finishFlashlight(UkeQtFlashlightStatus status, const QJsonObject &report = {});
  UkeQtLedState led_{};
  std::unique_ptr<UkeQtLedJob, decltype(&uke_qt_led_drop)> ledJob_{nullptr, uke_qt_led_drop};
  std::unique_ptr<QSocketNotifier> ledNotifier_;
  QString ledError_;
  QVariantMap ledRule_;
  bool ledRuleBusy_ = false;
  QString ledRuleError_;
  void runLedRule(const QStringList &arguments);
  void sendLed();
  void finishLed(const char *report);
  using SettingJob = std::unique_ptr<UkeQtSettingJob, decltype(&uke_qt_setting_action_drop)>;
  SettingJob displayJob_{nullptr, uke_qt_setting_action_drop};
  std::unique_ptr<QSocketNotifier> displayNotifier_;
  std::unique_ptr<UkeQtDisplayProbe, decltype(&uke_qt_display_probe_drop)> displayProfileProbe_{nullptr, uke_qt_display_probe_drop};
  std::unique_ptr<QSocketNotifier> displayProfileNotifier_;
  SettingJob infraredJob_{nullptr, uke_qt_setting_action_drop};
  std::unique_ptr<QSocketNotifier> infraredNotifier_;
  QVariantMap motion_;
  void requestMotion(const QString &key, bool on);
  QVariantMap sensorEntries_, sensorSamples_;
  bool sensorSnapshotReady_ = false;
  quint64 sensorPage_ = 0;
  bool sensorBusy_ = false;
  QString sensorError_;
  void requestSensorFeatures(const QString &name, bool enable);
  QString usbProtectionBits_, usbProtectionError_;
  bool usbProtectionBusy_ = false, usbProtectionRunning_ = false;
  void runUsbProtection(const QString &next);
  SettingJob hardwarePolicyJob_{nullptr, uke_qt_setting_action_drop};
  std::unique_ptr<QSocketNotifier> hardwarePolicyNotifier_;
  QString hardwarePolicyError_;
  SettingJob chargeThresholdJob_{nullptr, uke_qt_setting_action_drop};
  std::unique_ptr<QSocketNotifier> chargeThresholdNotifier_;
  QString chargeThresholdMessage_;
  bool chargeThresholdFailed_ = false;
  SettingJob usbDeveloperJob_{nullptr, uke_qt_setting_action_drop};
  std::unique_ptr<QSocketNotifier> usbDeveloperNotifier_;
  QString usbDeveloperMessage_;
  bool usbDeveloperFailed_ = false;
  QString displayProfile_;
  void readDisplayProfile(const QString &expected = {});
  void finishDisplayProfile(UkeQtDisplayProfileResult result, const QString &expected);
  QString irMessage_, displayMessage_;
  bool irFailed_ = false, displayFailed_ = false;
  UkeQtOverlayView overlayView_{};
  std::unique_ptr<UkeQtOverlay, decltype(&uke_qt_overlay_drop)> overlayTask_{nullptr, uke_qt_overlay_drop};
  std::unique_ptr<QSocketNotifier> overlayNotifier_;
  void watchDisplayOverlay();
  void stopDisplayOverlayWatch();
  std::unique_ptr<UkeQtPackageJob, decltype(&uke_qt_package_job_drop)> packageJob_{nullptr, uke_qt_package_job_drop};
  std::unique_ptr<QSocketNotifier> packageNotifier_;
  QVariantMap packageOperation_;
  void finishPackage(std::uint32_t kind, const QJsonObject &report);
  QVariantMap changelog_{{"message",QString()}};
  QNetworkAccessManager *changelogNetwork_ = nullptr;
  QNetworkReply *changelogReply_ = nullptr;
  bool changelogOnline_ = false;
  void loadChangelog();
  QFutureWatcher<QVariantMap> systemErrorsScan_;
  QVariantMap systemErrors_;
  QFutureWatcher<QVariantMap> bootEventsScan_;
  QVariantMap bootEvents_;
  QFutureWatcher<QVariantMap> ufsEventsScan_;
  QVariantMap ufsEvents_;
  QFutureWatcher<QVariantMap> runtimePowerScan_;
  QVariantMap runtimePower_;
  QFutureWatcher<QVariantMap> localReportRead_;
  QString localReportSummary() const;
  QVariantMap localReport_;
  QFutureWatcher<QVariantMap> shaderShortcutJob_;
  QVariantMap shaderShortcut_;
  QFutureWatcher<QVariantMap> shaderFlatpaksJob_;
  QVariantMap shaderFlatpaks_;
  QFutureWatcher<QVariantMap> flatpakColdLaunchJob_;
  QVariantMap flatpakColdLaunch_;
  void startShaderShortcut(const QString &target, const QString &profile, const QString &branch,
                           int mib, bool automatic);
  QFutureWatcher<QVariantMap> thpShortcutJob_;
  QVariantMap thpShortcut_;
  QFutureWatcher<QVariantMap> cpuBoostShortcutJob_;
  QVariantMap cpuBoostShortcut_;
  QFutureWatcher<QVariantMap> fexShortcutJob_;
  QVariantMap fexShortcut_;
  QFutureWatcher<QVariantMap> shaderRetentionJob_;
  QVariantMap shaderRetention_;
  QFutureWatcher<QVariantMap> kwinFallbackJob_;
  QVariantMap kwinFallback_;
  QFutureWatcher<QVariantMap> remoteDesktopJob_;
  QVariantMap remoteDesktop_;
  QVariantMap faceUnlock_;
  QProcess faceUnlockJob_;
  QByteArray facePreviewBytes_;
  QByteArray deviceBoard_;
  QFutureWatcher<QByteArray> deviceInventory_;
  bool deviceInventoryLoading_ = false;
  std::unique_ptr<UkeQtBrightness, decltype(&uke_qt_brightness_drop)> brightnessTask_{
      nullptr, uke_qt_brightness_drop};
  std::unique_ptr<QSocketNotifier> brightnessNotifier_;
  std::uint64_t brightnessRevision_ = 0;
  int brightness_ = -1;
  void readScreenBrightness();
  void stopScreenBrightness();
  void stopReads();
  void readKernel(const QString &kind);
  void watchSettingJob(SettingJob &job, std::unique_ptr<QSocketNotifier> &notifier,
                       std::function<void(UkeQtSettingOutcome)> done);
  void next();
  void finish(const Result &result);
  void stopHistoryRead();
public:
    QObject *usbSession() { return &usbSession_; }
  QObject *bootSelector() { return &bootSelector_; }
  QObject *splash() { return &splash_; }
  explicit Settings(Fixture fixture, QObject *parent = nullptr, bool restricted = false);
  ~Settings() override;
  QVariantMap topic() const;
  QVariantList information() const;
  QVariantMap history() const { return history_; }
  QVariantMap bootReport() const;
  QObject *chargeTelemetry() { return &chargeTelemetry_; }
  QObject *audioOutputs() { return &audioOutputs_; }
  QObject *audioPriorities() { return &audioPriorities_; }
  QObject *localAi() { return &localAi_; }
  QObject *hdrConversion() { return &hdrConversion_; }
  QObject *immersiveMedia() { return &immersiveMedia_; }
  Q_INVOKABLE void inspectMedia(const QUrl &source);
  Q_INVOKABLE void playMedia(bool sdr, bool headphones);
  QObject *pressureTask() { return &pressureTask_; }
  Q_INVOKABLE void pickPressureForegroundWindow();
  Q_INVOKABLE void startPressureTask(const QString &program, const QString &argumentLines, const QString &directory,
                                    const QString &foregroundPid, bool cpuPressure);
  Q_INVOKABLE void startIoBudgetTask(const QString &program, const QString &argumentLines, const QString &directory,
                                    const QString &budgetDirectory, int level);
  Q_INVOKABLE void convertHdrVideo(const QUrl &source, const QUrl &destination, const QString &extension, int bitrate);
  Q_INVOKABLE void runLocalAi(const QUrl &model, const QString &prompt, bool vulkan,
                              int contextTokens, const QString &cacheFormat, const QString &gpuLayers);
  QStringList supportedChargeProtocols() const;
  bool chargeMiFc2Unavailable() const;
  Q_INVOKABLE void setChargingVisible(bool visible);
  QVariantMap chargingThresholds() const;
  QVariantMap chargingThresholdLimits() const;
  QVariantMap nightChargingSchedule() const;
  bool applyChargingThresholds(const QString &start, const QString &end);
  static bool verifiedChargingThresholds(const QJsonObject &reply, int start, int end);
  QVariantMap flashlight() const;
  QVariantMap notificationLed() const;
  QVariantMap infrared() const;
  QVariantMap desktopDisplay() const;
  QObject *miracast() { return &miracast_; }
  Q_INVOKABLE bool findMiracast();
  Q_INVOKABLE bool findMiracastSources(bool visible = false);
  Q_INVOKABLE bool startAndroidAuto();
  Q_INVOKABLE bool sendMiracastFile(const QString &receiver, const QUrl &file);
  Q_INVOKABLE bool connectMiracast(const QString &receiver, const QString &mode);
  QVariantMap hardwarePolicies() const;
  QVariantMap screenMotion() const { return motion_; }
  Q_INVOKABLE void refreshMotion();
  Q_INVOKABLE void setMotion(const QString &key, bool on);
  QVariantMap sensorFeatures() const;
  Q_INVOKABLE void refreshSensorFeatures();
  Q_INVOKABLE void readSensorSamples();
  Q_INVOKABLE void setSensorFeature(const QString &name, bool enable);
  QVariantMap usbProtection() const;
  Q_INVOKABLE void loadUsbProtection();
  Q_INVOKABLE void setUsbProtection(bool locked, bool chargeOnly);
  Q_INVOKABLE void setHardwarePolicy(const QString &kind,bool enabled);
  QVariantMap displayResources() const;
  Q_INVOKABLE void readDisplayResources();
  Q_INVOKABLE void setDisplayOverlay(bool enabled);
  QVariantMap videoRefresh() const;
  Q_INVOKABLE void playVideosWithMatchedRefresh(const QList<QUrl> &files);
  QVariantMap changelog() const { return changelog_; }
  QVariantMap systemErrors() const { return systemErrors_; }
  Q_INVOKABLE void scanSystemErrors(int olderBoot = -1);
  QVariantMap bootEvents() const { return bootEvents_; }
  Q_INVOKABLE void scanBootEvents();
  QVariantMap packageOperation() const { return packageOperation_; }
  QVariantList deviceInformation() const;
  bool deviceInventoryLoading() const { return deviceInventoryLoading_; }
  QVariantMap displayLink() const;
  QVariantMap displayPlan() const;
  Q_INVOKABLE void requestDisplayPlan(int depth);
  Q_INVOKABLE void requestDisplayPlanWithout(int depth, const QVariantList &excluded);
  QVariantList linuxPartitions() const;
  QVariantMap diskEncryption() const;
  Q_INVOKABLE void convertRoot(bool encrypt, const QString &password, bool confirmed);
  QVariantMap ufsEvents() const { return ufsEvents_; }
  Q_INVOKABLE void sampleUfsEvents();
  QVariantMap runtimePower() const { return runtimePower_; }
  Q_INVOKABLE QVariantList runtimePowerTargets() const;
  Q_INVOKABLE void sampleRuntimePower(const QString &device);
  QVariantMap localReport() const { return localReport_; }
  Q_INVOKABLE void inspectLocalReport(const QString &report, const QString &later);
  Q_INVOKABLE bool copyLocalReportSummary() const;
  Q_INVOKABLE bool saveLocalReportSummary(const QUrl &url) const;
  QVariantMap shaderShortcut() const { return shaderShortcut_; }
  QVariantMap shaderFlatpaks() const { return shaderFlatpaks_; }
  QVariantMap flatpakColdLaunch() const { return flatpakColdLaunch_; }
  QVariantMap thpShortcut() const { return thpShortcut_; }
  QVariantMap cpuBoostShortcut() const { return cpuBoostShortcut_; }
  QVariantMap fexShortcut() const { return fexShortcut_; }
  bool hasFex() const { return uq::fexAvailable(); }
  bool hasFexVulkan() const { return uq::fexVulkanAvailable(); }
  Q_INVOKABLE void addFexShortcut(const QString &name, const QString &application,
                                  const QString &argumentLines, const QString &directory,
                                  bool vulkan, bool terminal);
  Q_INVOKABLE void updateThpShortcut(const QString &executable, const QString &mode, bool remove);
  Q_INVOKABLE void updateCpuBoostShortcut(const QString &executable, int minimum, int duration, bool remove);
  QVariantMap shaderRetention() const { return shaderRetention_; }
  Q_INVOKABLE void requestShaderRetention(const QString &profile, const QString &branch, int keep, bool apply);
  Q_INVOKABLE void createShaderShortcut(const QString &executable, const QString &profile, int mib, bool automatic);
  Q_INVOKABLE void refreshShaderFlatpaks();
  Q_INVOKABLE void createFlatpakShaderShortcut(const QString &app, const QString &branch, int mib, bool automatic);
  Q_INVOKABLE void launchFlatpakWithFreshCache(const QString &app, const QString &branch, int mib);
  QVariantMap kwinFallback() const { return kwinFallback_; }
  Q_INVOKABLE void runKwinFallback(const QString &profile, const QString &action);
  QVariantMap remoteDesktop() const { return remoteDesktop_; }
  QVariantMap faceUnlock() const { return faceUnlock_; }
  Q_INVOKABLE void runFaceUnlock(const QString &action);
  Q_INVOKABLE void cancelFaceEnrollment();
  Q_INVOKABLE void runRemoteDesktop(const QString &action, int minutes);
  QVariantMap updateChannel() const;
  QObject *nfc() { return &nfc_; }
  QObject *manager() { return &manager_; }
  QVariantMap usbPolicy() const;
  QVariantMap usbDeveloper() const;
  Q_INVOKABLE void setUsbDeveloper(bool enabled);
  bool busy() const { return uke_qt_settings_reads_busy(reads_.get()); }
  QString notice() const { return notice_; }
  QString updated() const { return updated_; }
  Q_INVOKABLE QVariantList topics(int area, const QString &search = {}) const;
  Q_INVOKABLE QString summary(int area) const;
  Q_INVOKABLE bool open(const QString &id);
  Q_INVOKABLE void refresh();
  Q_INVOKABLE void stop();
  Q_INVOKABLE void close();
  Q_INVOKABLE void loadHistory(unsigned seconds = 86400);
  Q_INVOKABLE QVariantList choices(const QString &kind) const;
  Q_INVOKABLE QString localPath(const QUrl &url) const;
  QVariantMap storageCopy() const;
  Q_INVOKABLE void startStorageCopy(const QString &source, const QString &destination, int level);
  Q_INVOKABLE void startStorageArchive(const QString &source, const QString &destination, int level);
  Q_INVOKABLE void cancelStorageCopy();
  Q_INVOKABLE QVariantList nativeLinks(int area) const;
  Q_INVOKABLE bool openNative(const QString &id);
  Q_INVOKABLE void setFlashlight(bool enabled);
  Q_INVOKABLE void setFlashlightBrightness(int percent);
  Q_INVOKABLE void previewLed(const QColor &color,int percent);
  Q_INVOKABLE void stopLedPreview();
  Q_INVOKABLE void loadLedRule();
  Q_INVOKABLE void saveLedRule(bool enabled, const QString &pattern, const QString &color, int level, int seconds);
  Q_INVOKABLE void previewLedRule();
  Q_INVOKABLE void sendInfrared(const QString &code);
  Q_INVOKABLE void setDisplayPreference(const QString &id,const QString &value);
  Q_INVOKABLE void setScreenBrightness(int percent);
  Q_INVOKABLE void runPackageOperation(const QString &operation,const QString &channel = {});
  Q_INVOKABLE QVariantList actionChoices(const QString &id, const QString &key) const;
signals:
  void videoRefreshChanged();
  void changed();
  void historyChanged();
  void changelogChanged();
  void systemErrorsChanged();
  void bootEventsChanged();
  void ufsEventsChanged();
  void runtimePowerChanged();
  void localReportChanged();
  void storageCopyChanged();
  void shaderShortcutChanged();
  void shaderFlatpaksChanged();
  void flatpakColdLaunchChanged();
  void thpShortcutChanged();
  void cpuBoostShortcutChanged();
  void fexShortcutChanged();
  void shaderRetentionChanged();
  void kwinFallbackChanged();
  void remoteDesktopChanged();
  void faceUnlockChanged();
  void deviceInformationChanged();
};
} // namespace uq
