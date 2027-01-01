# Uke stateful video integration

## Fedora on POCO Pad X1

The [Core Meta recipe](../uke-core-meta/packaging/README.md) builds the
stateful VA driver and ships the video session files. The UHD path reuses
eligible NV12 and P010 surfaces. Encoder uploads can reuse a private
surface only while its layout and ownership permit it. Other inputs retain
the copy path.

Core Meta 1.12.0 lets a first private CPU upload to a 3840×2160 NV12 or
P010 surface use the encoder DMA-BUF. A later export first synchronizes
and migrates that storage to a shareable allocation. PRIME imports and
explicit display and VPP requests keep their existing cache modes. VP9
slices share their read-only storage until submission. A writable remap
preserves the pending picture. The compressed decoder input still uses
the V4L2 bitstream queue.

Core Meta 1.14.0 extends direct VP9 capture to compatible 3840×2160 AVC
and HEVC outputs, including HEVC surfaces with 2176 coded rows. The
driver checks decode order, layout and completion before returning the
picture. A persistent output with an incompatible initial layout keeps
the copy path. This change does not alter Chrome's encoder profiles,
the display colour mode or the system power profile.

Core Meta 1.15.0 can expose each completed 4K AVC or HEVC packet directly
from an exported Iris buffer. Up to two coded segments may hold a slot
across VA remaps or encoder shutdown. The driver copies packets when the
queue needs those slots, export is unavailable or copy mode is requested.
Tightly pitched NV12 inputs with different chroma offsets transfer only
the visible rows in each plane.

Starting with Core Meta 1.16.0, patch 0022 extends direct VP9 capture to smaller 8-bit pictures, such as
1280×720, 1920×1080 and 2560×1440, when the surface and Iris layouts
match exactly. Other layouts use the copy path.

Core Meta 1.17.0 also supports direct capture below UHD for 8-bit AVC
and HEVC Main. The driver requires a matching NV12 surface and confirmed
zero display delay. Streams with unconfirmed ordering retain the copy path.

Patch 0024 applies bitrate and frame rate changes to the running encoder.
Congestion control in calls and WebCodecs changes both between pictures,
which previously ended the session. A frame rate that Iris refuses leaves
the last accepted one in place and the bitrate is scaled to compensate.
The patch also imports NV12 surfaces whose chroma plane is page aligned
rather than a multiple of the pitch, as Mesa allocates 1920x1080.

After a frame rate change, the bitrate is accurate only if the kernel
forwards that change to the firmware while streaming. Older kernels keep
the initial rate, so halving the frame rate also halves the bitrate. Run
`tests/live-rate-contract.sh SOURCE_DIR` for the host checks.

### Google Chrome stable

Core Meta includes an optional desktop launcher for SDR playback since 1.4.0.
Run these commands as the desktop user. No login service is required.

```sh
uke-chrome-video status
uke-chrome-video enable
```

After closing Chrome normally, launch it from the desktop. The profile uses
sRGB throughout that browser instance, skips unchanged non-root render
passes where supported and disables HDR video metadata passthrough. It keeps
the system audio output, power profile, CPU scheduling and browser sandbox.
For wide-gamut or HDR work, return to the system launcher with
`uke-chrome-video disable` and start a new Chrome instance.

For sustained 4K60 playback on the POCO Pad X1, `uke-chrome-video efficient`
selects the SDR options, disables Chrome's video-specific BeginFrame
throttling and places the new browser process and its children on CPUs
3–6. This affects all tabs in that instance and may slow other applications
inside Chrome. It leaves the system power profile unchanged. If the CPU
layout, inherited CPU set or scheduling permissions are unsuitable, the
launcher falls back to ordinary SDR. Run `uke-chrome-video enable` to
return to unrestricted SDR.

`status` reports `system`, `sdr`, `efficient` or `refresh`. If a Chrome
update changes the desktop file, repeat the chosen command to refresh it.
Starting with 1.4.1, repeating the current setting leaves an up-to-date
managed file untouched.
All three desktop actions keep their original arguments. Custom or edited
overrides are preserved. The commands leave browser profiles and direct
command-line launches unchanged.

Run `make check-chrome` as an unprivileged build user with Node.js 22 or
later and desktop-file-utils. See the [browser checks](tests/chrome/README.md)
for playback measurements and limits.

### Share a Chrome window

For a Miracast display, run `uke-chrome-video shortcut` as the desktop
user. Right-click Chrome in the application launcher and choose
**Share a window with Miracast**. In Uke Control, open **Wireless display**,
select the display and the window option, then approve the Chrome window
in Plasma. Only the selected window is shown. System audio is shared.
The shortcut keeps the current Chrome launch options. On a stock launcher,
`status` reports `miracast` while the shortcut is installed. Use `disable`
to return to the original launcher.

For Google Cast, use Chrome’s **Cast** menu and pin the toolbar icon. A
tablet administrator can also run `sudo uke-chrome-video cast-pin` to keep
the icon visible for all Chrome profiles. Chrome may place it in the
overflow menu on narrow screens. This enables a managed browser policy.
Use `sudo uke-chrome-video cast-status` to inspect the Uke setting or
`sudo uke-chrome-video cast-unpin` to restore normal toolbar controls.
After changing the policy, close Chrome normally and reopen it. An
existing media router restriction takes precedence. Google Cast requires
a compatible receiver on the same network.

## Historical packaging

Date: 26 October 2026. Target: POCO Pad X1 / Xiaomi Pad 7, SM7675.

COPR publication now belongs to the existing `uke-additional` source family.
The child RPM keeps the name `uke-vaapi-v4l2`; the standalone source-package
record and its six historical builds are retired after source/rollback
preservation. Family source3e83bf0 produces additional1.0.0-10 and backend
1.0.0-1 from the reviewed revision0.6 code. All36 planned RPM names start with
`uke-`. Native AArch64 build11210929 succeeds in the existing test directory
and produces34 RPMs; the two empty parent declarations produce no binary.
All34 signatures, header/payload digests, source-family identities and payload
audits pass. No Python payload, direct Python requirement or Python scriptlet
is found. The five backend fixtures pass. The libaccounts-glib suite reports
a D-Bus session failure that the inherited recipe tolerates; this is not an
all-tests-passed result. No new source family or Chromium rebuild is introduced.
Tablet delivery and its resolved dependency/render/backend regressions remain
open. Future FFmpeg integration also belongs to
the existing family; the source-only client candidate below is not published
as an independent COPR package.

Default VA initialization passes on Fedora and Linux 7.3.0-14/15 with signed
revision 0.4. One coordinator-owned query as UID1000, without driver/path/device
overrides, loads the MSM alias and returns seven decode/four encode profile
entrypoint pairs at 04:23:02 UTC. The earlier default query failed because that
alias was absent. Profile-wide acceptance remains open.

On26October, kernel7.3.0-15 produces30/30 exact NV12 reference frames for
one native H264 constrained-baseline320x240 session. A separate High/B2
session produces one corrupt frame and five firmware fatal errors despite
FFmpeg exit0. Further native tests stop pending diagnosis. VA/Chrome video,
other modes, lifecycle and sustained acceptance are not established.

Iris and VIDEOCC are loaded in this controlled window. Iris uses video1/video2;
video0 belongs to NT36532 touch. DP remains active at 10 bpc / 30 bpp after the
query, and the saved kernel interval contains only audit-related messages.
A separate normal Chrome156 trial on kernel14 passes FD732 Canvas/WebGL pixels
and context restoration; its initialized decode list has eight mapped rows.
GPU sandbox remains false and WebGPU obtains no adapter. The physical monitor
was already black; pixel readback does not qualify visible presentation. A prior release-9
display fault remains unresolved; shared-display codec workloads and lifecycle tests
are separate gates. Cold-boot module activation is not qualified by this
explicit-load trial. Further experiments require a controlled hardware window.

The experimental package pins Radxa libva-v4l2 at
`6d03c3f8fb19b86f84b2b6c60ff20d1402f0ac41`. It intersects the implemented
profiles with V4L2 coded formats, raw formats and profile menus. This is API
availability, not decoded-frame or encoded-bitstream acceptance.

The tested default-discovery command is:

```sh
env -u LIBVA_DRIVER_NAME -u LIBVA_DRIVERS_PATH \
  -u IRIS_VAAPI_DEVICE -u IRIS_VAAPI_ENCODER_DEVICE \
  vainfo --display drm --device /dev/dri/renderD128
```

Revision 0.4, COPR 11206106, replaces installed revision 0.2 in a one-package
signed DNF transaction. It retains the upstream MSM alias so default discovery
works without an environment override in the controlled kernel-14 query.
It uses a separate test repository. Codec, sandbox, rendering and application
acceptance remain required before normal-channel promotion.
FastCV/CDSP VPP is disabled. Revision 0.1 does not advertise Main10 encode.
The installed revision retains revision 0.2's P010 input and matching
HEVC Main10 parameters;
it advertises that profile only when the kernel exposes both P010 and the
Main10 profile menu. Native bitstream, precision and GPU/import validation
remain open. AV1 has no admitted Uke source/runtime evidence.

Source revision 0.3 replaces the fixed 240-fps and 245-Mbit/s encode checks
with runtime bitrate-control bounds and returned Q16 frame-rate validation.
Host checks cover 480-fps requests, fractional rates and driver refusal or
substitution. Native AArch64 COPR 11205969 and its build fixtures pass; the
signed 0.3 package is not installed separately, while its code is included in
installed 0.4. These checks do not establish
tablet throughput. The fixed VA dimension
bounds and the full native/application test matrix remain open.

Revision 0.5 is a separate source candidate. It queries V4L2 frame-size bounds
per codec/direction and uses them in VA attributes, surface queries and encode
validation. A fresh GPU-enabled host build and profile/dimension, VA-query,
Main10/P010 and rate fixtures pass. Native AArch64 COPR 11206385, signature,
payload and unchanged runtime dependencies also pass. It is not installed. These axis bounds do
not promise every width/height pair or sustained rate; kernel macroblock
admission and measured output remain required. Discrete-only enumeration is
not advertised. The installed revision 0.4 remains the default-query baseline.

On kernel 7.3.0-10, explicit `vainfo` exposes H264 Constrained Baseline/Main/High and HEVC
Main decode/encode, plus HEVC Main10 and VP9 Profile 0/2 decode. Native Main10
encode remains gated out. No new non-audit kernel message appears after either
query. This proves backend initialization and queried API availability, not
frame production or Chrome acceleration.

Build requires the original distribution Meson 1.12.1-2.fc46, which uses
Python on the build host. Meson is the upstream build system; replacing it
would create an unnecessary parallel build recipe. No Python file, build
tool or Python runtime is included in the video RPM.

The native Linux 7.3 platform candidate is integrated into the normal source
preparation and built as kernel 7.3.0-6 in COPR 11205247. The signed matched
RPMs are installed with DNF; RPM verification and the native current-slot
preflight and recoverable boot pass. Shared release 9 retains that source and
the gate correction, but the provider-only display failure remains open.
The exact private runtime
firmware is installed through a local DNF package and stays outside the COPR
source RPM.

Remaining work: qualify native firmware/HFI under workload, validate
H264/HEVC/VP9 sessions and end-to-end Main10 encode, and execute the
codec, lifecycle, performance and application matrix from the research report.

On 26 October, the unchanged native Main10 patch also applies to saved
kernel-13 Iris source. Main10/capability contracts and a Clang-23 AArch64
driver cross-build pass. This does not build or install a complete kernel;
Main10 encode remains unavailable until a matched kernel delivery and real
P010/bitstream validation pass.
