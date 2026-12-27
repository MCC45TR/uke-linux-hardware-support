# Uke Control changes

## 3.130.0 — 2026-12-27

Preview advertised high refresh rates on a DisplayPort monitor and
encode 1080p240 NV12 video with Iris. Measure the Wi-Fi link during
a transfer, route a player to multiple Bluetooth receivers and prepare
a private LE Audio broadcast configuration.

## 3.129.1 — 2026-12-27

Limit how long audio recovery can wait at login. Skip recovery if the saved
profile is incomplete or ambiguous. Ignore incomplete board identifiers in
audio, dock and video checks.

## 3.129.0 — 2026-12-27

Run wired ADB in an isolated shell with a separate transfer folder for each
trusted computer. Keep the existing lock preference and MTP permissions.

## 3.124.4 — 2026-12-27

Restore MTP and PTP folder listings under the USB service security policy while keeping links and other mounts private.

## 3.124.3 — 2026-12-27

Keep the screen proximity switch available when the system also detects body proximity sensors. HEVC recording now uses a dedicated reader for the pipe that controls temporal layers.

## 3.124.2 — 2026-12-27

Recognize all four speaker monitor channels when reporting the call processing status.

## 3.124.1 — 2026-12-27

Keep the short microphone check compatible with earlier releases. Use `ukectl microphone processing verify-echo` for the extended check.

## 3.124.0 — 2026-12-27

Browse visible home folders and files with MTP or select a narrower folder. Hidden paths, links and nested mounts are excluded. USB and MTP identify the tablet model. Compatible hosts can negotiate SuperSpeed or SuperSpeed Plus with a capable controller and cable.

## 3.123.0 — 2026-12-27

Trust a wired ADB computer from a KDE dialog after comparing its RSA fingerprint. Forget saved keys in USB settings. Interactive ADB terminals now support resizing and true color. Shell commands report their exit status and separate error output.

## 3.122.0 — 2026-12-27

Restore call processing on Stable and Dev kernels. Check both speaker monitor channels and measure echo suppression with a synthetic test that opens no devices.

## 3.121.0 — 2026-12-27

Choose independently whether connecting or removing USB power wakes the tablet display. Both options start off under Sleep & wake in the terminal menu.

## 3.120.0 — 2026-12-26

Start local HTP inference from any directory, choose automatic or HVX matrix execution and read a single printed label with `uke-htp label IMAGE`. The optional models stay in the desktop account.

## 3.119.0 — 2026-12-26

Check the running root mapping, hardware key device, both boot slots, kernel approval and power requirements with `uke-control test encryption`. Add `--json` for scripts.

## 3.118.0 — 2026-12-26

Show verified offline update and kernel slot transitions in Plymouth and the desktop session. Observe GDM handoff and route authorized Recovery and Fastboot requests through the existing system helpers.
Report thermal shutdown only when the kernel explicitly confirms the cause.

## 3.117.1 — 2026-12-26

Return ADB shell output and forwarded data even when the computer sends no new input.

## 3.117.0 — 2026-12-26

Meter the visible face and search dim frames with local contrast correction. Send optional screen light levels to the Plasma lock screen.

## 3.116.0 — 2026-12-26

Report panel limits and Focus Pen connections.

## 3.115.0 — 2026-12-26

Prepare the recognition models while the lock screen starts the camera. Use tablet orientation to find the face sooner and check identity and liveness concurrently on supported CPUs.

## 3.114.0 — 2026-12-26

Keep the current USB session across screen locks or pause until unlock. Set a separate automatic USB profile for newly connected cables. Require an unlocked local seat and a fresh file grant on each new connection.
## 3.113.0 — 2026-12-26

Recognize kernels ending in `-senemos-development` on Dev and `-senemos` on Stable. Updates and cleanup keep existing `-unstable` rollback slots protected.

## 3.112.0 — 2026-12-26

Manage wired USB profiles with `ukectl usb mode`. File sharing requires local authorization for each attachment. ADB requires an unlocked session and a trusted computer. The new profiles need kernel support for revocation on disconnect.

## 3.111.2 — 2026-12-26

Prevent the crackling that could start when a microphone and the speakers or DisplayPort audio ran together on the POCO Pad X1. Playback keeps one more 10 ms period in its buffer.

## 3.111.1 — 2026-12-26

Use all four built-in speakers for mono, 2.1, 3.0 and 3.1 playback on the POCO Pad X1. Channel tests, surround sound and applications that disable upmixing keep their own placement.

## 3.111.0 — 2026-12-26

Inspect six optional sensor providers with `ukectl sensors features discovery`. Request one by name as administrator to check its metadata without activating a stream. Query supported read-only battery groups with `ukectl battery firmware --help`. Availability depends on the running kernel and firmware.

## 3.110.0 — 2026-12-26

Keep Recovery in step with the kernel on the POCO Pad X1. Each A/B kernel update now writes the Recovery its kernel build pins to the same slot, reads it back and selects the slot only after both match. The other slot keeps its kernel and Recovery as the fallback. A Recovery that is not a Uke carrier, such as the OEM image, is retained once under /var/lib/senemos/kernel-update before its first replacement. Kernels without a Recovery pin leave the slot's Recovery unchanged.

## 3.109.2 — 2026-12-26

Use all four built-in speakers for stereo playback on the POCO Pad X1. Keep left and right channels separate and respect applications that disable upmixing.

## 3.109.1 — 2026-12-26

Keep the built-in speaker equalizer available after creating or restoring a user account. The rule applies to the POCO Pad X1 speaker output.

## 3.109.0 — 2026-12-25

Turn off the displays after three idle minutes at the Plasma login
screen. Keep a power key press from shutting down the tablet at the
login screen. KWin handles wake input. Desktop power settings and system
sleep preferences are unchanged.

## 3.108.0 — 2026-12-25

Automatic A/B kernel updates can prepare the inactive slot at 20% battery
with or without a charger. Below 20%, the updater waits for a power event
and checks the battery again. Manual installation and rollback keep their
existing power requirements.

## 3.107.4 — 2026-12-24

Recognize both supported NT36532 touchscreen names when switching the
tablet display to the stationary keyboard.

## 3.105.1 — 2026-12-22

Load the adaptive microphone and paired camera sources in the default desktop session.

## 3.105.0 — 2026-12-22

Use the current desktop language for Uke Recovery. Session startup and
changes to the Plasma or locale configuration refresh the preference.
Run `ukectl recovery locale` to check the selected language.

## 3.104.0 — 2026-12-22

Add adaptive microphone processing for calls and separate front and back video inputs.

## 3.103.0 — 2026-12-22

Show progress while checking repositories, downloading packages and verifying
the transaction. Interactive terminals group package changes by action before
confirmation. JSON and redirected output keep their existing format.

## 3.102.0 — 2026-12-22

Automatic brightness for supported external monitors follows tablet posture
and cover state. It holds the last level when both sensors are covered.

## 3.101.0 — 2026-12-22

Match kernel deployment packages by version and architecture. Defer an
incomplete kernel set or a failed trial while other eligible updates proceed.
Wait briefly for the kernel updater lock. Recognize an already approved boot
after an interrupted update and finish the remaining channel records.

## 3.100.0 — 2026-12-22

Wait briefly for busy package managers and retry interrupted downloads once
with a private cache. Run `update` again to finish an interrupted update
when package installation succeeded and no boot work remains.

## 3.99.0 — 2026-12-22

Preview or repair Uke repositories with `update repair`. Detect additional
Rawhide release formats, retain exclusions during migration to Dev and retry
a failed metadata query once for transient connection errors.

## 3.98.1 — 2026-12-22

Fix update checks on Fedora Rawhide desktop and mobile editions. Recognize
the previous Unstable repository during migration to Dev. Use compatible
DNF5 repository options and accept current RPM signature output.

## 3.93.0 — 2026-12-21

Read USB-C mode, thermal removal, CC toggle and load switch codes with
`sudo ukectl battery firmware port_policy --json` on compatible kernels.
The firmware may return cached values. This command changes no settings.

## 3.85.1 — 2026-12-18

Detect double-tap wake on the native Uke touchscreen even when the SPI bus
number changes. Report the wake permission and gesture state separately.

## 3.85.0 — 2026-12-17

Follow the next alarm from KClock, GNOME Clocks or a session hint set with
`ukectl charge next-alarm HH:MM`. Use `clear` to remove the hint. It does
not ring. Select `charge night-schedule on alarm` to use the earliest alarm
within twelve hours, falling back to learned charging when unavailable.

## 3.84.1 — 2026-12-17

Let Plasma return to idle after brief background traffic. Track slower
transfers on the same network interface and in the same direction.

## 3.84.0 — 2026-12-17

Ask Plasma to defer automatic sleep during sustained network transfers
while the battery-powered tablet is locked. Leave the display policy
unchanged and release the request after two quiet readings.

## 3.83.1 — 2026-12-17

Keep the locked tablet screen off after a timer wakes Plasma under a closed
cover when the active lid action turns the display off and no external
display is connected.

## 3.83.0 — 2026-12-16

Recognize a dedicated Fedora root selected by the Senemos unified
initramfs. Check the mounted UFS partition, kernel release and boot slot
against the current initramfs report. Shared updates still require the
registered layout and the existing Android and Fedora checks.

## 3.82.4 — 2026-12-16

Install the Qt Core and XML libraries needed by Android media preparation
when Waydroid is present. GNOME and Plasma use their own Control interfaces.

## 3.82.3 — 2026-12-16

Allow fresh Dev installations to use the kernel modules provided by the
Dev kernel. Existing Stable and legacy installations remain supported.

## 3.82.2 — 2026-12-16

Keep the Xiaomi MI FC2 verifier running when USB-C power delivery updates
the connected device. Unplugging the cable still stops verification.

## 3.78.0 — 2026-12-12

Add an optional notification light for GNOME and Plasma. Choose the colour,
brightness, duration and pattern. The RGB service sleeps between events.

## 3.0.2 — 2026-11-30

Order fitted speaker discovery after protected speaker provisioning. Use a
UTF-8 locale for Plasma display settings and adaptive refresh. Published as
an AArch64 update through [COPR](https://copr.fedorainfracloud.org/coprs/build/11408493/).

## 2.8.0 — 2026-11-01

Add a declared unstable package transition for the reviewed at-spi2-core,
GStreamer, libwacom and GNU runtime families, including installed development
children. Require a compatible core selection before enabling returns. Accept
only original Fedora candidates from admitted repositories with the owning
source, vendor, architecture, release and version floor. Retain all unrelated
removal, private-data and kernel protections. This release alone does not
withdraw any producer or install the replacement cohort.

## 2.7.1 — 2026-11-01

Merge the Control 2.7.0 qualified source with the independent stable, test and
unstable channel policy. Preserve the terminal client, microphone selector,
private firmware protection, retained kernel cohorts and interrupted-operation
receipts. Use the updater transaction interface for boot finalization so the
updater retains ownership of automatic policy and selected userdata profiles.
Keep driver interface 2 compression controls and their cached-state limits.
Native/package qualification and physical acceptance are separate checks.

## 2.7.0 — 2026-10-31

Add saved, event-driven microphone channel selection and bounded JSON status
to the CLI and bilingual TUI. Keep the kernel-owned raw four-channel source,
explicit targets and existing recordings. Default auto creates no additional
audio path. AEC/NS/AGC and uncalibrated automatic profiles remain unsupported;
CPU, energy and physical acceptance are not measured. See [MICROPHONE.md](docs/guides/microphone.md).

## 2.6.0 — 2026-10-30

Replace the three-pane TUI with task menus, explicit Back/Continue navigation
and full option explanations. Add terminal touch targets, drag scrolling,
screen keyboard/keypad and typed confirmation entry. Keep read ownership,
existing backend approvals and C++ client API v1. See [TUI.md](docs/guides/terminal-interface.md) for
input compatibility and separate source, package and physical acceptance limits.

## 2.5.1 — 2026-10-30

Open the optional TUI when `uke-control` is entered in an interactive terminal.
Recognize Fedora's explicit numeric Rawhide prerelease identity and correct
root/nonroot trusted-layout fixture expectations. Release 2 was built as COPR
11232669 and installed through signed DNF transaction 239; that terminal check
did not execute a device control.

## 2.5.0 — 2026-10-30

Add the bilingual C++ terminal frontend and shared typed client catalog with
124 actions, plans, bounded read ownership and private receipts.
