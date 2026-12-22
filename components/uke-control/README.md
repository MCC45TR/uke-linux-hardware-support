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
