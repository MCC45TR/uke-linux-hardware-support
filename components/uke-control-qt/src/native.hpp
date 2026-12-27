// SPDX-License-Identifier: MIT
#pragma once
#include <cstddef>
#include <cstdint>

extern "C" std::int32_t uke_qt_action_area(const char *id, const char *category, bool maintenance);
extern "C" char *uke_qt_navigate(const std::uint8_t *document, std::size_t length);
extern "C" char *uke_qt_action_guide(const std::uint8_t *document, std::size_t length);
struct UkeQtSettingsReads;
enum UkeQtSettingsReadSource : std::uint32_t {
  UkeQtSettingsReadIdle, UkeQtSettingsReadRunning, UkeQtSettingsReadCatalog,
  UkeQtSettingsReadKernel, UkeQtSettingsReadRefused,
};
struct UkeQtSettingsRefresh { bool inventory, monitor; };
struct UkeQtSettingsSelection { UkeQtSettingsReadSource source; const char *id; };
extern "C" UkeQtSettingsReads *uke_qt_settings_reads_new();
extern "C" void uke_qt_settings_reads_drop(UkeQtSettingsReads *reads);
extern "C" UkeQtSettingsRefresh uke_qt_settings_reads_refresh(
    UkeQtSettingsReads *reads, const std::uint8_t *document, std::size_t length);
extern "C" UkeQtSettingsSelection uke_qt_settings_reads_next(UkeQtSettingsReads *reads);
extern "C" const char *uke_qt_settings_reads_current(const UkeQtSettingsReads *reads);
extern "C" bool uke_qt_settings_reads_busy(const UkeQtSettingsReads *reads);
extern "C" void uke_qt_settings_reads_clear(UkeQtSettingsReads *reads);
extern "C" bool uke_qt_settings_reads_waiting(const UkeQtSettingsReads *reads, const char *id);
extern "C" bool uke_qt_settings_reads_finish(UkeQtSettingsReads *reads, const char *id);
extern "C" void uke_qt_settings_reads_charging_sources(UkeQtSettingsReads *reads);
extern "C" bool uke_qt_settings_reads_display_plan(UkeQtSettingsReads *reads, int depth, bool usb_page);
extern "C" bool uke_qt_settings_reads_display(UkeQtSettingsReads *reads, bool simulation, bool restricted,
                                               bool display_page);
extern "C" std::int32_t uke_qt_wet_touch_filter_value();
struct UkeQtOverlayWindow;
enum UkeQtOverlayPhase : std::uint32_t {
  UkeQtOverlayNoPanel, UkeQtOverlayWaiting, UkeQtOverlayMeasuring, UkeQtOverlayStopped, UkeQtOverlayInactive,
};
enum UkeQtOverlayModeLabel : std::uint32_t {
  UkeQtOverlayUnknown, UkeQtOverlayActiveVrr, UkeQtOverlayInactiveVrr, UkeQtOverlayNominalOnly,
};
enum UkeQtOverlayInput : std::uint32_t {
  UkeQtOverlayStart, UkeQtOverlayOutputsChanged, UkeQtOverlaySessionReady, UkeQtOverlayFrameReady,
};
struct UkeQtOverlayUpdate {
  UkeQtOverlayPhase phase;
  UkeQtOverlayModeLabel mode;
  std::uint32_t frequency, nominal;
};
struct UkeQtOverlayToolkit {
  void *context;
  void (*watchPanel)(void *, std::int32_t);
  void (*display)(void *, UkeQtOverlayUpdate);
  void (*quit)(void *);
};
struct UkeQtOverlayOpen { UkeQtOverlayWindow *window; std::int32_t status; };
extern "C" UkeQtOverlayOpen uke_qt_overlay_window_open(bool wayland);
extern "C" std::int32_t uke_qt_overlay_window_session_fd(const UkeQtOverlayWindow *window);
extern "C" void uke_qt_overlay_window_dispatch(UkeQtOverlayWindow *window, std::uint32_t input,
                                               const UkeQtOverlayToolkit *toolkit);
extern "C" void uke_qt_overlay_window_drop(UkeQtOverlayWindow *window);
struct UkeQtWaydroidStatus { char *document, *error; bool busy, launchReady, googleReady; };
struct UkeQtWaydroidRequest { char *error, *googleId; };
enum UkeQtWaydroidEdition : std::uint32_t { UkeQtWaydroidInvalid, UkeQtWaydroidAllowed, UkeQtWaydroidConflict };
extern "C" UkeQtWaydroidStatus uke_qt_waydroid_status(const std::uint8_t *data, std::size_t size, bool simulation);
extern "C" std::uint32_t uke_qt_waydroid_check_edition(const std::uint8_t *existing, std::size_t existingSize,
                                                      const std::uint8_t *requested, std::size_t requestedSize);
struct UkeQtWaydroidRunner;
enum UkeQtWaydroidOperation : std::uint32_t {
  UkeQtWaydroidOpen = 1, UkeQtWaydroidClose, UkeQtWaydroidRefresh,
  UkeQtWaydroidInstallVanilla, UkeQtWaydroidInstallGapps, UkeQtWaydroidGoogleId, UkeQtWaydroidLaunch,
};
enum UkeQtWaydroidEventKind : std::uint32_t {
  UkeQtWaydroidNoEvent, UkeQtWaydroidStatusEvent, UkeQtWaydroidRequestEvent, UkeQtWaydroidLaunchFailure,
};
struct UkeQtWaydroidEvent { std::uint32_t kind; UkeQtWaydroidStatus status; UkeQtWaydroidRequest request; bool showId; };
extern "C" UkeQtWaydroidRunner *uke_qt_waydroid_runner_new();
extern "C" void uke_qt_waydroid_runner_drop(UkeQtWaydroidRunner *runner);
extern "C" std::int32_t uke_qt_waydroid_runner_fd(const UkeQtWaydroidRunner *runner);
extern "C" bool uke_qt_waydroid_runner_send(const UkeQtWaydroidRunner *runner, std::uint32_t operation);
extern "C" UkeQtWaydroidEvent uke_qt_waydroid_runner_take(const UkeQtWaydroidRunner *runner);
extern "C" bool uke_qt_wfd_available_sink(const std::uint8_t *elements, std::size_t length);
struct UkeQtMiracastScan;
struct UkeQtMiracastSender;
struct UkeQtMiracastLink;
enum UkeQtMiracastScanNotice : std::uint32_t {
  UkeQtMiracastScanPending, UkeQtMiracastScanReceivers, UkeQtMiracastScanFinished,
  UkeQtMiracastScanNoNetwork, UkeQtMiracastScanNoP2p, UkeQtMiracastScanStartFailed, UkeQtMiracastVisibilityFailed,
};
enum UkeQtMiracastEvent : std::uint32_t {
  UkeQtMiracastIdle, UkeQtMiracastPortalReady, UkeQtMiracastStreaming,
  UkeQtMiracastStartFailed, UkeQtMiracastInvalidStatus, UkeQtMiracastDisconnected,
  UkeQtMiracastEnded, UkeQtMiracastLinkFailed, UkeQtMiracastTimedOut, UkeQtHeadUnitIdentityMissing,
};
struct UkeQtMiracastSenderEvent { std::uint32_t kind, width, height, fps; };
extern "C" UkeQtMiracastScan *uke_qt_miracast_scan_start();
extern "C" UkeQtMiracastScan *uke_qt_miracast_sources_start(bool visible);
extern "C" bool uke_qt_miracast_visibility_available();
extern "C" std::int32_t uke_qt_miracast_scan_fd(const UkeQtMiracastScan *scan);
extern "C" UkeQtMiracastScanNotice uke_qt_miracast_scan_take(const UkeQtMiracastScan *scan);
extern "C" void uke_qt_miracast_scan_stop(UkeQtMiracastScan *scan);
extern "C" char *uke_qt_miracast_scan_peers(const UkeQtMiracastScan *scan);
extern "C" bool uke_qt_miracast_scan_can_connect(const UkeQtMiracastScan *scan, const char *peer, const char *mode);
extern "C" void uke_qt_miracast_scan_drop(UkeQtMiracastScan *scan);
enum UkeQtMiracastLinkStatus : std::uint32_t {
  UkeQtMiracastLinkPending, UkeQtMiracastLinkReady, UkeQtMiracastActivationFailed,
  UkeQtMiracastNoAddress, UkeQtMiracastLinkLost, UkeQtMiracastLinkCancelled, UkeQtMiracastNegotiationTimeout,
};
struct UkeQtMiracastLinkEvent { UkeQtMiracastLinkStatus status; std::uint32_t address; std::int32_t prefix; };
extern "C" UkeQtMiracastLink *uke_qt_miracast_link_start(const UkeQtMiracastScan *scan, const char *peer, bool extended);
extern "C" std::int32_t uke_qt_miracast_link_fd(const UkeQtMiracastLink *link);
extern "C" UkeQtMiracastLinkEvent uke_qt_miracast_link_take(const UkeQtMiracastLink *link);
extern "C" void uke_qt_miracast_link_drop(UkeQtMiracastLink *link);
extern "C" bool uke_qt_android_auto_available();
extern "C" UkeQtMiracastSender *uke_qt_android_auto_start();
extern "C" UkeQtMiracastSender *uke_qt_miracast_sender_start(const std::uint8_t *mode, std::size_t size, const std::uint8_t *file, std::size_t bytes, std::uint32_t height);
extern "C" std::int32_t uke_qt_miracast_sender_fd(const UkeQtMiracastSender *sender);
extern "C" UkeQtMiracastSenderEvent uke_qt_miracast_sender_take(const UkeQtMiracastSender *sender);
extern "C" bool uke_qt_miracast_sender_reserve_link(const UkeQtMiracastSender *sender);
extern "C" bool uke_qt_miracast_sender_link(const UkeQtMiracastSender *sender, std::uint32_t address, std::int32_t prefix);
extern "C" void uke_qt_miracast_sender_drop(UkeQtMiracastSender *sender);
struct UkeQtTimeline;
struct UkeQtMonitor;
enum UkeQtMonitorPageChange : std::uint32_t {
  UkeQtMonitorPageUnsupported, UkeQtMonitorPageRetained, UkeQtMonitorPageChanged,
};
enum UkeQtMonitorTask : std::uint32_t {
  UkeQtMonitorTaskIdle, UkeQtMonitorTaskSimulatedSystem, UkeQtMonitorTaskSimulatedSensors,
  UkeQtMonitorTaskSystem, UkeQtMonitorTaskSensors,
};
struct UkeQtMonitorSessionState {
  const char *page;
  std::int32_t interval_seconds;
  std::uint32_t generation;
  bool reading, active, follow_up;
};
struct UkeQtMonitorSchedule { std::int32_t interval_ms, limit_ms; };
struct UkeQtMonitorCompletion { bool accept, close_reader; };
extern "C" UkeQtMonitor *uke_qt_monitor_new();
extern "C" void uke_qt_monitor_drop(UkeQtMonitor *monitor);
extern "C" UkeQtMonitorPageChange uke_qt_monitor_session_open(UkeQtMonitor *monitor, const char *page);
extern "C" UkeQtMonitorSessionState uke_qt_monitor_session_state(const UkeQtMonitor *monitor);
extern "C" UkeQtMonitorSchedule uke_qt_monitor_session_start(UkeQtMonitor *monitor, bool writing);
extern "C" void uke_qt_monitor_session_pause(UkeQtMonitor *monitor);
extern "C" void uke_qt_monitor_session_close(UkeQtMonitor *monitor, bool native_reader_removed);
extern "C" bool uke_qt_monitor_session_interval(UkeQtMonitor *monitor, std::int32_t seconds);
extern "C" UkeQtMonitorTask uke_qt_monitor_session_sample(UkeQtMonitor *monitor, bool simulation,
                                                          bool other_job_running);
extern "C" UkeQtMonitorCompletion uke_qt_monitor_session_finish(UkeQtMonitor *monitor);
extern "C" void uke_qt_monitor_reset(UkeQtMonitor *monitor);
extern "C" char *uke_qt_monitor_events(const UkeQtMonitor *monitor);
extern "C" char *uke_qt_monitor_observe(UkeQtMonitor *monitor, UkeQtTimeline *timeline,
                                        const std::uint8_t *document, std::size_t size);
extern "C" bool uke_qt_monitor_select_sensor(UkeQtMonitor *monitor, UkeQtTimeline *timeline,
                                             const std::uint8_t *id, std::size_t size);
extern "C" char *uke_qt_monitor_observe_sensors(const UkeQtMonitor *monitor, UkeQtTimeline *timeline,
                                                const std::uint8_t *document, std::size_t size);
struct UkeQtMonitorRead;
struct UkeQtMonitorSample { char *document; bool ready; };
extern "C" UkeQtMonitorRead *uke_qt_monitor_read_open();
extern "C" bool uke_qt_monitor_read_request(const UkeQtMonitorRead *reader, const char *mode);
extern "C" std::int32_t uke_qt_monitor_read_fd(const UkeQtMonitorRead *reader);
extern "C" UkeQtMonitorSample uke_qt_monitor_read_take(const UkeQtMonitorRead *reader);
extern "C" void uke_qt_monitor_read_drop(UkeQtMonitorRead *reader);
extern "C" UkeQtTimeline *uke_qt_timeline_new();
extern "C" void uke_qt_timeline_drop(UkeQtTimeline *timeline);
extern "C" void uke_qt_timeline_clear(UkeQtTimeline *timeline);
extern "C" void uke_qt_timeline_gap(UkeQtTimeline *timeline);
extern "C" char *uke_qt_timeline_plot(const UkeQtTimeline *timeline, const std::uint8_t *name, std::size_t length,
                                      std::int32_t seconds, double maximum, std::int32_t interval);
extern "C" char *uke_qt_session_report(const UkeQtTimeline *timeline, const std::uint8_t *document,
                                       std::size_t length, bool includeSamples);
extern "C" char *uke_qt_read_changelog(const std::uint8_t *data, std::size_t length);
extern "C" char *uke_qt_frequency_refusal(const char *device, const char *field, const char *value);
extern "C" char *uke_qt_resource_setting(const char *id, std::size_t length, const char *proc, const char *sys);
extern "C" char *uke_qt_resource_observations(const char *domain, const char *proc, const char *sys);
extern "C" char *uke_qt_scan_system_errors(const std::uint8_t *data, std::size_t size, int older);
extern "C" char *uke_qt_load_boot_events();
extern "C" char *uke_qt_update_channel(const std::uint8_t *data, std::size_t size, bool has_error);
struct UkeQtKernelRead;
struct UkeQtKernelReply;
struct UkeQtKernelObservation {
  UkeQtKernelReply *reply;
  const std::uint8_t *data;
  std::size_t length;
  std::int32_t status;
  bool ready, truncated, timedOut;
};
extern "C" UkeQtKernelRead *uke_qt_kernel_read_start(const std::uint8_t *kind, std::size_t length);
extern "C" std::int32_t uke_qt_kernel_read_fd(const UkeQtKernelRead *task);
extern "C" UkeQtKernelObservation uke_qt_kernel_read_take(const UkeQtKernelRead *task);
extern "C" void uke_qt_kernel_reply_drop(UkeQtKernelReply *reply);
extern "C" void uke_qt_kernel_read_drop(UkeQtKernelRead *task);
struct UkeQtKernelSetting;
enum UkeQtKernelSettingSubmission : std::uint32_t {
  UkeQtKernelSettingRefused, UkeQtKernelSettingStale, UkeQtKernelSettingStarted, UkeQtKernelSettingUnavailable,
};
enum UkeQtKernelSettingOutcome : std::uint32_t {
  UkeQtKernelSettingPending, UkeQtKernelSettingConfirmed, UkeQtKernelSettingRejected, UkeQtKernelSettingFailed,
};
struct UkeQtKernelSettingLaunch { UkeQtKernelSetting *job; UkeQtKernelSettingSubmission submission; };
struct UkeQtKernelSettingCompletion { UkeQtKernelSettingOutcome outcome; char *reason; };
extern "C" UkeQtKernelSettingLaunch uke_qt_kernel_setting_start(const std::uint8_t *document, std::size_t length);
extern "C" std::int32_t uke_qt_kernel_setting_fd(const UkeQtKernelSetting *job);
extern "C" UkeQtKernelSettingCompletion uke_qt_kernel_setting_take(const UkeQtKernelSetting *job);
extern "C" void uke_qt_kernel_setting_drop(UkeQtKernelSetting *job);
struct UkeQtNfc;
enum UkeQtNfcProbe : std::uint32_t { UkeQtNfcBusy, UkeQtNfcSimulated, UkeQtNfcReady };
enum UkeQtNfcServiceResult : std::uint32_t { UkeQtNfcPending, UkeQtNfcStarted, UkeQtNfcFailed };
struct UkeQtNfcServiceLaunch { std::int32_t fd; bool attempted; };
extern "C" UkeQtNfc *uke_qt_nfc_new(bool simulation, bool restricted);
extern "C" void uke_qt_nfc_drop(UkeQtNfc *session);
extern "C" UkeQtNfcProbe uke_qt_nfc_probe(const UkeQtNfc *session);
extern "C" bool uke_qt_nfc_seek(UkeQtNfc *session, bool supported);
extern "C" std::int32_t uke_qt_nfc_scan_timeout_ms();
extern "C" bool uke_qt_nfc_accept_target(UkeQtNfc *session);
extern "C" void uke_qt_nfc_stop_scan(UkeQtNfc *session);
extern "C" UkeQtNfcServiceLaunch uke_qt_nfc_service_start(UkeQtNfc *session);
extern "C" UkeQtNfcServiceResult uke_qt_nfc_service_take(const UkeQtNfc *session);
extern "C" void uke_qt_nfc_service_finish(UkeQtNfc *session);
struct UkeQtSettingJob;
struct UkeQtSettingLaunch { UkeQtSettingJob *job; bool admitted; };
enum UkeQtSettingOutcome : std::uint32_t {
  UkeQtSettingPending, UkeQtSettingConfirmed, UkeQtSettingCancelled,
  UkeQtSettingAgentUnavailable, UkeQtSettingAdmissionDenied, UkeQtSettingFailed, UkeQtSettingProfileUnavailable,
};
extern "C" UkeQtSettingJob *uke_qt_charge_apply_start(const std::uint8_t *start, std::size_t startLength,
                                                     const std::uint8_t *end, std::size_t endLength);
extern "C" UkeQtSettingJob *uke_qt_usb_developer_start(bool enabled);
extern "C" std::int32_t uke_qt_setting_action_fd(const UkeQtSettingJob *task);
extern "C" UkeQtSettingOutcome uke_qt_setting_action_take(const UkeQtSettingJob *task);
extern "C" void uke_qt_setting_action_drop(UkeQtSettingJob *task);
extern "C" UkeQtSettingLaunch uke_qt_hardware_policy_start(bool dsc, bool enabled);
extern "C" UkeQtSettingLaunch uke_qt_infrared_start(const std::uint8_t *code, std::size_t size);
struct UkeQtPackageJob;
enum UkeQtPackageKind : std::uint32_t { UkeQtPackageRefused, UkeQtPackageCheck, UkeQtPackageUpdate, UkeQtPackageSwitch };
struct UkeQtPackageLaunch { UkeQtPackageJob *job; std::uint32_t kind; };
extern "C" UkeQtPackageLaunch uke_qt_package_job_start(const std::uint8_t *operation, std::size_t operationSize,
                                                        const std::uint8_t *channel, std::size_t channelSize,
                                                        const std::uint8_t *report, std::size_t reportSize,
                                                        bool hasError, bool offered);
extern "C" void uke_qt_package_job_drop(UkeQtPackageJob *job);
extern "C" std::int32_t uke_qt_package_job_fd(const UkeQtPackageJob *job);
extern "C" char *uke_qt_package_job_take(const UkeQtPackageJob *job);
extern "C" bool uke_qt_ndef_read_limit(std::size_t rows, std::size_t used, std::size_t size);
extern "C" char *uke_qt_ndef_text(const std::uint8_t *data, std::size_t size);
struct UkeQtChargeTelemetry;
extern "C" UkeQtChargeTelemetry *uke_qt_charge_telemetry_start(bool previouslyConnected);
extern "C" std::int32_t uke_qt_charge_telemetry_fd(const UkeQtChargeTelemetry *task);
extern "C" char *uke_qt_charge_telemetry_take(const UkeQtChargeTelemetry *task);
extern "C" void uke_qt_charge_telemetry_drop(UkeQtChargeTelemetry *task);
extern "C" bool uke_qt_charge_thresholds_verified(const std::uint8_t *data, std::size_t size, std::int32_t start, std::int32_t end);
struct UkeQtUsbDeveloperState { bool available, readyToStart; };
extern "C" UkeQtUsbDeveloperState uke_qt_usb_developer_state(const std::uint8_t *data, std::size_t size, bool stale);
extern "C" char *uke_qt_linux_partitions(const std::uint8_t *data, std::size_t size);
extern "C" char *uke_qt_hardware_policies(bool simulation);
extern "C" char *uke_qt_device_inventory();
extern "C" char *uke_qt_device_information(const char *inventory, const char *status);
extern "C" bool uke_qt_infrared_available();
enum UkeQtDisplayProfileFlags : std::uint32_t { UkeQtHasEdid = 1, UkeQtHasSrgb = 2, UkeQtHasP3 = 4 };
enum UkeQtDisplayProfileResult : std::uint32_t {
  UkeQtDisplayPending, UkeQtDisplayUnknown, UkeQtDisplayEdid, UkeQtDisplaySrgb, UkeQtDisplayP3,
};
struct UkeQtDisplayProbe;
extern "C" std::uint32_t uke_qt_display_profiles(const std::uint8_t *name, std::size_t nameLength);
extern "C" std::int32_t uke_qt_display_white_balance();
extern "C" UkeQtSettingLaunch uke_qt_display_white_balance_start(const std::uint8_t *value, std::size_t size);
extern "C" bool uke_qt_display_live_vrr();
enum class UkeQuickSetting : std::uint32_t { Night, Vrr, Wet, Automatic, Strength, NightTarget, Warmth };
extern "C" UkeQtSettingLaunch uke_qt_quick_setting_start(UkeQuickSetting kind, std::uint32_t value);
extern "C" UkeQtSettingJob *uke_qt_tray_charge(std::uint32_t start, std::uint32_t end);
extern "C" UkeQtSettingJob *uke_qt_tray_serial(bool enabled);
extern "C" UkeQtSettingLaunch uke_qt_tray_sleep(bool enabled);
extern "C" UkeQtSettingLaunch uke_qt_display_apply_profile(const std::uint8_t *name, std::size_t nameLength,
                                                          const std::uint8_t *profile, std::size_t profileLength,
                                                          const char *home);
extern "C" UkeQtSettingLaunch uke_qt_display_wet_touch_start(bool enabled);
extern "C" UkeQtSettingLaunch uke_qt_desktop_preference_start(const std::uint8_t *id, std::size_t idLength,
                                                              const std::uint8_t *value, std::size_t valueLength);
extern "C" UkeQtDisplayProbe *uke_qt_display_probe_start(const std::uint8_t *name, std::size_t nameLength, const char *home);
extern "C" std::int32_t uke_qt_display_probe_fd(const UkeQtDisplayProbe *task);
extern "C" UkeQtDisplayProfileResult uke_qt_display_probe_take(const UkeQtDisplayProbe *task);
extern "C" void uke_qt_display_probe_drop(UkeQtDisplayProbe *task);
extern "C" bool uke_qt_native_module_available(const std::uint8_t *id, std::size_t length, const char *pluginsPath);
extern "C" bool uke_qt_native_module_open(const std::uint8_t *id, std::size_t length, const char *pluginsPath);
struct UkeQtOverlay;
enum UkeQtOverlayNotice : std::uint32_t { UkeQtOverlayState, UkeQtOverlayLaunchFailed, UkeQtOverlayChangeFailed };
struct UkeQtOverlayView { UkeQtOverlayNotice notice; bool ready, available, active, pending; };
extern "C" UkeQtOverlay *uke_qt_overlay_start(const char *executable);
extern "C" std::int32_t uke_qt_overlay_fd(const UkeQtOverlay *task);
extern "C" UkeQtOverlayView uke_qt_overlay_take(const UkeQtOverlay *task);
extern "C" void uke_qt_overlay_request(const UkeQtOverlay *task, bool enabled);
extern "C" void uke_qt_overlay_drop(UkeQtOverlay *task);
enum UkeQtLedCommandKind : std::uint32_t { UkeQtLedIdle = 0, UkeQtLedSetColor = 1, UkeQtLedAutomatic = 2 };
struct UkeQtLedCommand { std::uint32_t kind, rgb, percent; };
struct UkeQtLedState { bool testing, pending; UkeQtLedCommand queued; };
struct UkeQtLedJob;
struct UkeQtLedView { bool available, camera, battery; };
struct UkeQtLedResult { char *report; bool ready; };
extern "C" UkeQtLedView uke_qt_led_view(const char *document, bool stale);
extern "C" UkeQtLedJob *uke_qt_led_start(UkeQtLedCommand command);
extern "C" std::int32_t uke_qt_led_fd(const UkeQtLedJob *job);
extern "C" UkeQtLedResult uke_qt_led_take(const UkeQtLedJob *job);
extern "C" void uke_qt_led_drop(UkeQtLedJob *job);
extern "C" bool uke_qt_led_preview(UkeQtLedState *state, std::uint32_t rgb, std::int32_t percent);
extern "C" bool uke_qt_led_automatic(UkeQtLedState *state);
extern "C" UkeQtLedCommand uke_qt_led_next(UkeQtLedState *state);
extern "C" void uke_qt_led_complete(UkeQtLedState *state, bool confirmed);
extern "C" UkeQtSettingLaunch uke_qt_brightness_profile_start(std::uint32_t mode);
struct UkeQtBrightness;
enum UkeQtBrightnessEventKind : std::uint32_t {
  UkeQtBrightnessPending, UkeQtBrightnessState, UkeQtBrightnessFailed,
};
struct UkeQtBrightnessEvent { std::uint64_t revision; std::int32_t percent; UkeQtBrightnessEventKind kind; };
extern "C" UkeQtBrightness *uke_qt_brightness_start();
extern "C" std::int32_t uke_qt_brightness_fd(const UkeQtBrightness *task);
extern "C" UkeQtBrightnessEvent uke_qt_brightness_take(const UkeQtBrightness *task);
extern "C" void uke_qt_brightness_set(const UkeQtBrightness *task, std::uint64_t revision, std::int32_t percent);
extern "C" void uke_qt_brightness_drop(UkeQtBrightness *task);
extern "C" char *uke_qt_resource_refusal(const char *document, const char *value, std::size_t length);
extern "C" char *uke_qt_resource_rates(const char *before, const char *after, double seconds);
extern "C" char *uke_qt_application_scope(const char *unit, std::size_t length);
struct UkeQtHistoryReading {
  std::int64_t time;
  double percent;
  std::uint32_t state;
};
extern "C" char *uke_qt_battery_history(const UkeQtHistoryReading *, std::size_t, std::int64_t, std::int64_t);
struct UkeQtBatteryHistory;
enum UkeQtBatteryHistoryStatus : std::uint32_t {
  UkeQtBatteryHistoryPending, UkeQtBatteryHistoryReport, UkeQtBatteryHistoryUnavailable,
  UkeQtBatteryHistoryMissing, UkeQtBatteryHistoryMultiple, UkeQtBatteryHistoryInvalid,
};
struct UkeQtBatteryHistoryReply { char *report; UkeQtBatteryHistoryStatus status; };
extern "C" UkeQtBatteryHistory *uke_qt_battery_history_start(std::uint32_t seconds);
extern "C" std::int32_t uke_qt_battery_history_fd(const UkeQtBatteryHistory *job);
extern "C" UkeQtBatteryHistoryReply uke_qt_battery_history_take(const UkeQtBatteryHistory *job);
extern "C" void uke_qt_battery_history_drop(UkeQtBatteryHistory *job);
struct UkeQtQuery;
struct UkeQtQueryEntry;
struct UkeQtQueryState {
  const std::uint8_t *output;
  std::size_t outputSize;
  const std::uint8_t *error;
  std::size_t errorSize;
  std::uint64_t elapsedMs;
  std::int32_t status;
  bool running, cancelled, timedOut, truncated, outputUsable;
};
extern "C" char *uke_qt_plan(const char *id, const char *parameters, char **error);
extern "C" char *uke_qt_catalog(char **error);
extern "C" char *uke_qt_load_fixture(const char *path, char **error);
extern "C" bool uke_qt_launch(const char *id, const char *parameters, const char *confirmation,
                              bool approved, char **message);
extern "C" UkeQtQuery *uke_qt_query_start(const char *id, const char *parameters, bool stream, char **error);
extern "C" std::int32_t uke_qt_query_fd(const UkeQtQuery *query);
extern "C" UkeQtQueryEntry *uke_qt_query_take(const UkeQtQuery *query);
extern "C" void uke_qt_query_state(const UkeQtQueryEntry *entry, UkeQtQueryState *state);
extern "C" void uke_qt_query_entry_drop(UkeQtQueryEntry *entry);
extern "C" void uke_qt_query_drop(UkeQtQuery *query);
struct UkeQtObservationStatus {
  std::int32_t exitStatus;
  bool running, cancelled, timedOut, truncated;
};
struct UkeQtFlashlightJob;
struct UkeQtFlashlightState { std::uint32_t level, step; bool available, on; };
enum UkeQtFlashlightStatus : std::uint32_t {
  UkeQtFlashlightPending, UkeQtFlashlightConfirmed, UkeQtFlashlightDenied, UkeQtFlashlightFailed,
};
struct UkeQtFlashlightResponse { char *report; UkeQtFlashlightStatus status; };
extern "C" UkeQtFlashlightState uke_qt_flashlight_state(const char *document, bool stale);
extern "C" UkeQtFlashlightJob *uke_qt_flashlight_start(bool brightness, std::uint32_t value);
extern "C" std::int32_t uke_qt_flashlight_fd(const UkeQtFlashlightJob *job);
extern "C" UkeQtFlashlightResponse uke_qt_flashlight_take(const UkeQtFlashlightJob *job);
extern "C" void uke_qt_flashlight_drop(UkeQtFlashlightJob *job);
extern "C" char *uke_qt_observation_view(const char *action, const std::uint8_t *output,
                                         std::size_t length, UkeQtObservationStatus status);
extern "C" char *uke_qt_settings_observation(const char *action, const std::uint8_t *output,
                                             std::size_t length, UkeQtObservationStatus status);
extern "C" void uke_qt_text_drop(char *value);

struct UkeQtHelpOption {
  const char *name, *value, *description;
};
struct UkeQtApplication {
  std::int32_t (*overlay)();
  std::int32_t (*appearance)(void *);
  std::int32_t (*open)(void *, const char *, const char *, const char *, bool, bool);
  void (*error)(const char *);
  std::int32_t (*help)(const char *, const UkeQtHelpOption *, std::size_t, bool);
};
extern "C" std::int32_t uke_qt_run(std::int32_t, const char *const *, const UkeQtApplication *, void *);
