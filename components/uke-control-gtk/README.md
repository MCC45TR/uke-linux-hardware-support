# Uke Control GTK

Uke Control GTK 1.3.0 uses GTK 4 and libadwaita. The package is
`uke-control-gui-gtk`. Start it as a normal user with `uke-control-gtk`.

## Finding a control

Open **Advanced** to search the Uke Control catalog by English or Turkish
description or by action ID. Use `--list-actions` to print the installed list
or `--start sensors.inventory` to open a particular action. The build checks
the 143 actions used by Uke Control Qt 1.82.1. The desktop exposes Stable and
Dev channels. Older channel values are handled by the backend.

Daily pages group charging and overnight schedules, display plans, lighting,
USB, networking, sensors, sound, video, partitions, updates and recovery.
**Kernel Manager** includes CPU and GPU limits, thermals, memory and storage
settings. Controls appear only for writable providers. Review current values
again after a change. **Applications** includes Waydroid, FEX and launch
profiles. Some tools require an optional provider on the device.

Running application limits apply to the selected process until it exits.
Use the Applications page for FEX, large-page, shader and CPU boost menu
entries. Select the same program and settings to remove a GTK shortcut.
The local model dialog uses an installed llama-server and an existing GGUF
file. It sends one prompt through a private Unix socket.

Use the sound page to list device names before editing audio priorities.
Enter names separated by commas and sign in again to apply them. To read
NDEF records, attach a supported powered NFC reader and start neard. The
built-in tag cannot scan external tags. The scan stops after 30 seconds.

Display configuration, remote desktop and authentication use GNOME settings.
Plasma lock-screen integration, KWin profiles, the panel applet and Plasma
Setup belong to Plasma. GTK does not install Uke Control Qt.

## Disk encryption

Select **Storage & memory** to encrypt a compatible Linux root. Back up your
files, keep the tablet plugged in and charge to at least 80%. Both boot slots
need compatible kernels. Keep the account password used for encryption for
recovery. Changing the login password later leaves the recovery password
unchanged. The hardware key unlocks the root during boot. An unlocked
bootloader limits protection.

On a mapped Uke root, select **Decrypt Linux disk** to remove protection.
The kernel verifies the original recovery password. Both operations require
explicit confirmation, administrator authorization and a restart.

## Build and checks

Use the adjacent Uke Control sources with CMake 3.20+, C++20, GTK 4.12+,
libadwaita 1.5+, PAM and JsonCpp development headers, Bash and patch.
The complete Fedora build also compiles the pinned Rust and C++ device
providers from the signed Uke sources. It uses the Fedora Cargo registry.

```sh
cmake -S . -B build
cmake --build build -j4
ctest --test-dir build --output-on-failure
tests/gui-smoke.sh build/uke-control-gtk
make srpm
```

Run with `--read-only` to block changes. For a device-free rehearsal use
`--fixture ../uke-control/tests/fixtures/tui.json`. The simulation disables
all external tools. Review and terminal launch do not establish that the
device accepted an operation.
