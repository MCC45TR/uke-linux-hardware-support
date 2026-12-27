# Uke Control for Qt

A native Qt 6 Kirigami frontend for Uke Control. Its Rust client shares action
metadata, request validation, and observations with the terminal interface.
The frontend uses original Kirigami and FormCard controls, the desktop palette,
and inherited theme icons.

## Face unlock in Plasma Setup

Choose **Set up** after entering your account details to start guided face
enrollment at your first Plasma sign-in. Authenticate when prompted and
follow the camera instructions. Successful enrollment enables Face on the
Plasma lock screen for that account. Your password remains available.
Choose **Skip** or continue without opting in to use your password alone.
You can enroll later under **System and updates → Face unlock**.

## Plasma quick controls

Add **Uke Control** in Plasma’s system tray settings or widget picker. The
existing tray entry is preserved on upgrade. Drag the two charge handles in
one-percent steps and confirm both limits with the check mark. Move the
flashlight slider to Off, Low or High. The tablet icon next to automatic
rotation restricts it to tablet mode. Turn on automatic brightness to choose
**Dim**, **Normal** or **Bright**. The widget uses the current light reading to
apply the selection immediately. Plasma learns the new level and continues
adjusting brightness as the surroundings change. Opening the widget alone
preserves your curve. Turning off USB
data keeps charging available and preserves the lock-screen policy.

Set True Tone strength in seven steps. Zero suspends adaptation. Switching
True Tone off and back on at zero restores full strength. The first valid
reading sets the reference. Adjust the manual balance in five steps from Cool to Warm,
even when the color sensor has no reading. Reset centers the slider and
keeps any reduction common to both channels. Night charging retains your saved
wake time. USB serial requires an attached host and USB Device mode. Use
Miracast to find a receiver, then mirror or extend your desktop. Selecting
a receiver starts Wi-Fi Direct while Plasma asks for approval. Closing
the popup keeps the stream running. Disconnect from the same widget.
Use the wet touch filter to reduce unintended touches and the sleep switch
to take performance cores offline during sleep.

In **Display → Wireless display**, select a display to share the internal
panel, extend the desktop, send a window or play a local media file. For
Chrome, choose the window in the Plasma dialog. Desktop sharing includes
system audio. File playback uses the selected file's audio. Full HD at
60 Hz is the default. Select a higher limit to request 2560 × 1440 or
3840 × 2160 at 60 Hz from a Miracast R2 display with matching AVC and
AAC support. The sharing status shows the negotiated mode. Video fits
inside the output frame without cropping.

**Receive on this tablet** searches for available Wi-Fi Direct sources.
Start sharing on the sending device and select it on the tablet. This
mode needs an active source that advertises its display capability and
accepts an invitation. The disposable group is bound to the application.
Playback is limited to unprotected streams. Automatic pairing and remote
control of the desktop are unavailable.

**Open Android Auto** starts the optional OpenAuto application. Use
`autoapp --check-identity` to check the authorized head unit identity and
the phone trust anchor before connecting a phone.

Choose **Off**, **Automatic** or **Always** under **VRR** to set the
internal display’s variable refresh rate policy in Plasma. **Minimum VRR**
adjusts the lower limit in Hz when the running driver supports live changes.
Neither control changes the saved boot floor or schedules a reboot.

The panel shows a Pogo keyboard while attached and a Focus Pen while
connected over Bluetooth. The pen battery level appears when reported.

## Android applications

Open **Android applications** from Applications. Choose
**GAPPS — Google Play included** or **Vanilla — without Google services**, then
select **Install Waydroid**. KDE requests administrator authorization. The
native installer uses original Fedora DNF/Waydroid packages and official OTA
channels. Its conditional RPM dependency requires Uke integration0.1.0-8 or
newer whenever Waydroid is installed, including when the installer installs it
later. This includes the qualified ARM64-only media/shared-storage correction.
The installer
checks complete image files, applies the packaged Uke graphics/window
defaults and enables the original container service. **Open Waydroid** then
starts Android as the normal desktop user. The `--waydroid` application option
opens this page without starting installation.

A fixed system service owns installation, so closing the interface does not
interrupt package installation or downloads. Returning reads persisted progress.
The service holds a shutdown/sleep inhibitor while it runs. Failed/interrupted
attempts can be retried. Only GAPPS/Vanilla and fixed operations are accepted;
there are no arbitrary command or image-URL inputs. A complete existing install
is reused, a different edition is preserved, and custom image locations are not
silently replaced. No application data is erased. An unsupported running kernel
requires a normal system update/restart; the installer never changes boot policy.

Google sign-in happens inside Android. If registration is required, the page
reads the GSF identifier through a separate authorized read and opens Google's
official registration page. The identifier is excluded from progress files/logs
and cleared on leaving the page. Account completion and game compatibility are
separate from successful installation. Original Fedora Waydroid retains its
upstream Python helpers under the existing distribution-package exception; no
project Python or on-device SDK/compiler is added.

## Everyday settings

Overview opens charge limits, brightness, USB and the on-screen keyboard
directly. Device, Access and applications, and Management group the main
destinations. Narrow windows also show the categories below Quick access.

Use **Display and lights** for screen gestures and both wired and wireless
displays. **Security** contains face unlock, USB access while locked and
disk encryption. **Applications** includes Waydroid, FEX launchers and local
AI. Open **Performance and sensors** for Senemos Kernel Manager. Kernel
and startup choices live under **System and updates**.

Ctrl+K searches pages and individual settings using English and Turkish
names. Back returns to the previous search. Find technical actions in
**Diagnostics and maintenance → Expert tools** or search them directly
from the settings search page.

Topic pages show related information directly, with readable labels, units,
availability and read times. Secondary measurements expand on request. The
battery, charging and software interfaces keep reported, requested and saved
values separate. Missing data is never interpreted as zero, Off or acceptance.
Unsupported charging requests and inconsistent boot metadata disable the daily
change entry; the expert backend retains its independent safeguards.

Preferences are edited within their topic and then reviewed. Small choice sets
use radio buttons, longer sets use native selection dialogs, and exact numeric
requests use bounded spin boxes. The flashlight offers its actual Off/Low/High
steps. File, folder and colour requests use native pickers. Available network,
USB and input identities are discovered without asking users to invent node
names. Original KDE settings modules are linked only when installed; their
applications and packages are not copied or forked.

## Battery history

The page discovers the actual power-supply battery through original UPower,
checks history support and reads bounded existing charge history asynchronously.
It does not assume that the composite DisplayDevice has history. Records use
actual timestamps and percentage/state values. Unknown-state markers, duplicate
timestamps and long uncovered spans break the line. Values outside the requested
window, malformed samples and invalid percentages are omitted; memory is bounded.

The native Qt plot uses the desktop palette and font, with a fixed percentage
axis and actual time coordinates. It does not resample missing periods into
zero or imply continuous coverage. No additional recording service, sleep poll,
history database or per-application energy estimate is added.

## Reads and reviewed changes

Only fixed, allowlisted topic observations run on entry. Queries are read-only,
bounded, serialized and cancellable; cached observations are shared with home
summaries. Sensor acquisition, firmware interrogation and attended tests remain
explicit expert actions. Raw provider output remains in the expert view.

The Rust client validates typed IDs and values before every request. Reviews
retain the frozen request, separate consent and required confirmation tokens.
Typed device actions retain authorization and backend qualification. Charging
thresholds use a dedicated authorized helper that confirms both percentages
through firmware readback. Kernel Manager and Waydroid use their fixed native
authorized helpers. The remaining typed actions use the frontend-request terminal path.
A terminal opening is not reported as operation completion, verified application
or physical hardware success. The GUI never automatically retries a mutation
or terminates an independently handed-off terminal operation when closed.

Run as the normal graphical-session user. A root GUI is refused. Simulation
uses the bounded org.uke.control.tui-fixture.v1 file, never falls through to real
queries and blocks all real mutations, native settings launches and handoffs.
Read-only mode independently refuses writes. Control characters remain escaped.

## Release history and translations

Open **System and updates → What’s new** to search titles, changes, dates and
version numbers. The application shows the latest twelve entries first.
Select **Show older releases** for the next twelve. Search covers the full
history and both the original and translated text. Kernel changes are grouped
by base-version transition.

The [release feed](https://raw.githubusercontent.com/MCC45TR/uke-linux-hardware-support/control-changelog/uke-control-qt/changelog/index.json)
uses the same schema as [the bundled history](changelog/index.json).
Uke Control loads its bundled copy first. For each section it accepts online
data only if it covers the bundled versions and starts at least as recently.
The reader accepts up to 128 KiB, 512 application entries, 32 kernel
transitions and 64 changes per entry.

The application and Plasma widget follow the desktop language. Translation
coverage varies by language. Some messages use machine translation. Missing
messages use the normal KDE language fallback. Release titles and changes use
the KI18n context `release note`. Keep product names, version numbers, units,
command arguments and numbered substitutions intact when translating.

## Packaging and validation

On POCO Pad X1, compile through COPR and install the signed application
through DNF. The RPM requires the matched Control frontend capabilities and
original Fedora Qt/KDE packages, including Kirigami Addons 1.9 or newer for the
native file/folder delegates. The existing RPM contains the application, widget
and three Plasma Setup catalogs. Run `bash tests/check-languages.sh` with GNU
gettext and jq to validate the catalogs before packaging.

The build-time suites cover every catalog guide, all topics, typed validation,
discrete controls, history ordering/gaps, zero/negative/unknown values, review
refusal, cancellation, theme icons and real QML scene placement. Set
UKE_QT_TEST_SCREENSHOTS to a private directory for window-only fixture captures.
Opt-in UKE_QT_TEST_DEVICE_READS=1 additionally reads installed providers and
existing UPower history. Device tests preserve incomplete reported boot evidence
rather than requiring a trial kernel to be accepted.

Source builds use CMake, Cargo, Qt Widgets/Qml/Quick/QuickControls2/DBus/Network
and KI18n. The RPM source includes the pinned CXX-Qt release to generate the
native Qt interface for Rust models. Cargo uses the shared Uke Control client
sources. The build checks action plans against the earlier C++ implementation.

The USB and dock page groups actual kernel accessory link speeds, runtime power,
USB Ethernet counters, Type-C data/power roles and advertised display modes.
Automatic connection handling is owned by UCSI; Host/Device requests are single
swaps rather than a saved forced mode. The charge page reads verified firmware
settings separately from write admission and offers paired start and stop
thresholds when admitted. The charging page can also show firmware-reported
night charging, battery pack authentication and the USB-C short-circuit latch,
alongside the kernel's connector temperature readings.
A fixed read-only PolicyKit helper handles these observations and the fitted
NFC tag's capability query.

The built-in FM19511 is a Type 2 tag, not an NFC reader. Explicit external NDEF
reading uses the original Qt NFC backend, with a 30-second deadline and local
plain-text presentation. Copy a displayed text record or review an HTTP/HTTPS
address before copying or opening it. A supported external reader is required. No EEPROM
contents are read or written by the built-in tag information page.

Senemos Kernel Manager combines live CPU/GPU observations with advertised
frequency limits and governor controls. Graphs are bounded, pause off-page and
show missing data as gaps; they do not record a background history. CPU load is
computed from kernel counters. GPU frequency is not a GPU utilization estimate.
The sensor page reuses the native sensor owner and preserves unknown sample age.
A reviewed single-attribute frequency request requires administrator authority,
checks the expected state and reads the value back. It never changes boot
configuration, voltage or thermal protection. Memory/swap and sleep/wake facts
and controls are presented together.

Senemos Kernel Manager resource pages (1.6)
-----------------------------------------

The overview links to CPU, GPU, memory, storage, thermal/sleep, application
profiles and diagnostics. Memory and storage keep their canonical settings
pages and are linked from the manager rather than duplicating their setters.
Graphs use bounded in-memory session samples and pause when leaving the page
or the application. Counter resets, missed samples and absent providers remain
missing data. Storage rates use 512-byte sectors and the actual root backing
queue; completion latency is a mean, not a percentile. UFS clocks are distinct
from GPU clocks. CPU die temperatures exclude board thermistors.

Runtime controls include advertised governors and frequencies, governor
parameters, root-queue scheduler/read-ahead/request policy, swappiness, THP,
KSM and MGLRU where exported. A fixed Polkit helper derives paths from typed
IDs, checks the reviewed value/provider again and reads back each change.
These controls do not create boot persistence. Memory and queue policies are
system-wide; the desktop power profile and thermal constraints remain relevant.

Application presets apply to active app scopes/services belonging to the
current systemd user manager. They change CPU weight and memory-high; CPU
quota is conditional on the runtime cgroup interface. They do not control
other users or system services. The target invocation and old resource state
are checked again before applying. A remembered last preset is informational;
it never automatically applies to a different transient unit or a new launch.

`uke-kernel-status [cpu|gpu|memory|storage|thermal|profiles|diagnostics]` prints
human-readable kernel observations without opening the GUI or requiring root.
Capabilities distinguish compiled support from a present, readable provider.
Zram, uclamp, scheduler extensions, DAMON and I/O caps need corresponding kernel
support and separately qualified controllers. An advertised suspend mode is
not a physical suspend qualification. The interface never invents GPU load or
starts an external scheduler automatically.

### Plasma quick settings

The Plasma widget uses the symbolic tablet icon. On POCO Pad X1, members
of the wheel group can apply its device settings without a password in
their active, unlocked local graphical session. The Polkit grant covers
the quick-setting helper only. Other processes running as that user in
the session can also request those same settings. The helper accepts only
the widget operations and retains device checks and readback.

### USB data restrictions

Open USB management in Uke Control. Both switches default to off and
require administrator authentication. Disconnect accessories and stop
USB serial mode before enabling charge-only mode. This setting takes
precedence over lock protection. Reconnect accessories after unlocking.

On the POCO Pad X1 the service watches logind and USB events. A missing
or inactive local user session is treated as locked. It applies the Linux
USB authorization default for existing and future host controllers and
pauses bound USB gadget functions. It preserves existing host devices on
lock and restores the original defaults when released. Keep USBGuard and
other USB policy managers separate. These controls do not disable charging,
DisplayPort alternate mode, firmware interfaces or recovery. They apply
after the service starts, with no pre-boot or hardware isolation guarantee.

## Startup screen

Open **System and updates → Startup screen** or run
`uke-control-qt --topic splash`. Check the last system update and
preview the system-wide Plymouth preferences. Saving requires authorization.
The early startup screen changes when a new boot image includes these
preferences. Saving leaves both boot slots untouched. Recovery and bootloader
Fastboot require a separate confirmation and a supported Uke reboot helper.

The preview includes a touch keyboard, an example update time and a thermal
shutdown message. These simulations run in the settings window. Use random
taps to try Turkish letters, uppercase letters and symbols. The keyboard
only counts taps and cannot unlock a disk. Press × or OK or leave the
preview to reset the count. The time and temperature examples
use no system measurements and trigger no update or shutdown.

With Uke Control 3.126.0, **Make visible for 45 seconds and find sources**
announces the tablet while scanning. Approve the system prompt and select
a trusted source. Stopping the search ends discovery. The announcement
expires automatically. Normal receive and send searches do not start it.

## Flashlight

Settings and the Plasma widget show the selected level and brightness percentage.
Use the slider or the minus and plus buttons in Settings. Changing the level
turns on the light. The number of levels follows the capability reported by
the flashlight service. Earlier kernels offer two levels.
