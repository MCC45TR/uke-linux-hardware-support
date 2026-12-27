# Uke Control

Native device status, diagnostics and settings for Xiaomi Pad 7 and
POCO Pad X1 on Fedora. Uke Control provides the Rust command line
and terminal interface in the `uke-control` RPM. The `ukectl` and
`uke-control-tui` command names remain available. Run `uke-control tui`
to open the terminal interface. The GTK and Qt applications use the
backend's versioned command protocol.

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
