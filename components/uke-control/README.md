# Uke Control

Native device status, diagnostics and settings for Xiaomi Pad 7 and
POCO Pad X1 on Fedora. Uke Control provides the Rust command line
and terminal interface in the `uke-control` RPM. The `ukectl` and
`uke-control-tui` command names remain available. Run `uke-control tui`
to open the terminal interface. The GTK and Qt applications use the
backend's versioned command protocol.

Use `ukectl projection status --json` to check installed wireless display
helpers and the tablet’s 1080p60 receiver mode. Select the outgoing
resolution in Uke Control’s wireless display settings. In a Wayland
session, run `ukectl projection sources` and pass
the numeric ID at the end of the selected source path to
`ukectl projection receive ID`. Press Ctrl+C to release the group.
`ukectl projection android-auto` opens the optional OpenAuto receiver.
These actions need Uke Control Qt 1.111.0 or later.

For phones that first need to find a display, run `ukectl projection visible`
from the active desktop. Approve the temporary system service when prompted.
It announces the tablet for 45 seconds and lists discovered sources.
Use `ukectl projection receive ID` to select a trusted source. Visibility
alone never accepts a connection. An existing Wi-Fi Display advertisement
takes precedence.

## External displays, video and wireless connections

Run these commands in the tablet's desktop session. Each command also
accepts `--help`.

- `ukectl display external list` lists compatible modes on enabled, directly
  connected DisplayPort outputs. For example,
  `ukectl display external DP-1 3840x2160@100` requests a listed mode.
  Use `2560x1440@240` for a compatible gaming display. Press Enter within
  15 seconds to keep the change. On timeout Control checks that the same
  monitor still has the requested mode before restoring its previous mode.
- `ukectl video iris-240 input.nv12 clip.mkv hevc` encodes tightly packed
  1920×1080 NV12 frames using Iris. Select `h264` for AVC. Supply 240 frames
  for each second of playback. The input occupies 746,496,000 bytes per
  second. Encoding speed depends on storage and available hardware capacity.
  Control publishes the new file only after checking the number of access
  units and the negotiated output format.
- `ukectl wifi peak wlan0` reports the current link. Substitute the station
  interface name. With a 160 MHz channel, `sudo ukectl wifi peak wlan0 trial`
  requests a temporary pause in power saving and samples the connection
  for 20 seconds. Run a transfer on your own LAN during the trial. The
  command restores the previous power setting on completion or interruption.
- `ukectl audio share list` lists attached Bluetooth audio outputs. Pass two
  or more of the displayed serials to `ukectl audio share`, for example
  `ukectl audio share 42 57`. Select **Uke Share** as the output of the
  intended player. Press Ctrl+C to remove the shared output. Run the list
  command again after reconnecting a receiver. This uses Fedora PipeWire
  and its combine-stream module. Receiver buffers may still differ.
- For receivers that support LE Audio broadcast, `ukectl audio share
  broadcast-config private.conf` writes a private WirePlumber fragment.
  It contains the broadcast code. Keep the file private and share the
  code only with intended receivers. This requires ISO broadcast support
  in the controller, BlueZ, PipeWire and LC3. Check existing Bluetooth roles
  before using the fragment in `~/.config/wireplumber/wireplumber.conf.d/`.
  At the next login, verify the broadcast output before routing an app to
  it. Remove the fragment and log in again to revert. Generating the file
  does not change a session or start a broadcast.

## Software channels

Use `ukectl channel status` to inspect enabled repositories. Channel commands
accept `stable` and `dev`. Existing unstable selections resolve to Dev.
Testing retirement requires the signed migration package. Do not change
repository files manually during an update.

- [Terminal interface](docs/guides/terminal-interface.md)
- [Command line](docs/guides/command-line.md)
- [Hexagon HTP launcher and offload checks](tools/npu/README.md)
- [Rear-camera measurements and autofocus](docs/rear-camera-api.md)
- [Charging](docs/guides/charging.md), [display and docks](docs/guides/display-and-docks.md), [sensors](docs/guides/sensors.md)
- [Update channels](docs/guides/update-channels.md) and [boot layout](docs/guides/boot-layout.md)
- [Diagnostics](docs/guides/diagnostics.md) and [hardware status](docs/guides/hardware-status.md)

The Rust application lives in `ukectl/`, and the RPM release recipes live
in `packaging/`. The earlier implementation in `src/` supplies comparison
fixtures for the native release tests. COPR distributes qualified releases
as signed Fedora packages.

## Local Hexagon inference

Run `uke-htp --check` as the active desktop user. This checks access and
starts CDSP on demand. For local inference, prepare the [Snapdragon b13548
runtime](https://github.com/ggml-org/llama.cpp/releases/tag/b13548) in
`~/npu-runtime/llama-b13548` and put the model in `~/Models`. The source
tools in `components/uke-control/tools/npu` provide the optional downloads.
No model or runtime is downloaded by the launcher.

Use `uke-htp cli -c 2048` for Qwen3 1.7B Q4_0. Set `UKE_MODEL` to select
another compatible local file, or `UKE_HTP_MATH=hvx` to select HVX instead
of automatic matrix selection. Managed CLI and server processes run inside
the prepared CDSP directory. Use absolute paths for additional file options.
The generic `uke-htp -- PROGRAM` interface preserves the caller's directory.

Use `prepare-model.sh --ocr` for the optional Granite Docling 258M Q8_0
model and projector. Then run `uke-htp label label.png` on a local image
of a single printed line. The CPU handles vision and HTP0 handles language
generation. Only the first complete heading or text is printed. Check it
against the image. Other lines are ignored and recognition may be wrong.
Set `UKE_OCR_DIR` for a different model directory.

## Root encryption diagnostics

Run `uke-control test encryption` on Uke or add `--json`. The existing
read-only slot inspector may ask for administrator authentication.
The command never enrolls a key, approves a kernel or changes the disk.
Exit 0 means the observed checks passed. In JSON, only `active: true`
confirms the live root is the Uke LUKS2 mapping. A plain root can pass the
preliminary checks. Exit 1 lists blockers and exit 64 indicates invalid
arguments. A missing or inaccessible mapping is reported as unknown.
The conversion helper still verifies the files, filesystem and swap at
request time. Test automatic unlock separately after reboot.
