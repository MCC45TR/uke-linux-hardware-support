# Uke Control GTK

Uke Control GTK 2.2.1 is written in Rust with GTK 4 and libadwaita. The package is
`uke-control-gui-gtk`. Start it as a normal user with `uke-control-gtk`.

## Finding a control

Choose **Find a tool** from Status or Advanced. Enter a tool name, an English
topic or a Turkish keyword such as `beyaz dengesi` or `şarj`. Tools that change
settings stay disabled in read-only mode. Select a result to open its page.
The application uses the shared Rust client for validation and asynchronous
reads. The installed backend handles privileged requests.

For a long result, use the page number to move through the text. **Copy all**
copies every displayed page of that report. Check the contents before sharing.
Expand **Raw observation** to view the captured data.

On **Status**, refresh **Accessories** to check the Pogo keyboard and Focus Pen.
The pen percentage appears when `ukectl battery pen --json` reports a level.
Missing telemetry is shown as unavailable. Fixture mode skips live reads.

Under **Battery & charging**, open `charge.thresholds`. Drag either handle or
use the two percentage fields. Both edit the same draft. Review the request
before applying it through the shared `ukectl` backend.

Under **Display & rotation**, supported drivers expose a live minimum refresh
rate for the active mode. Review the change and authorize it separately. The
saved boot preference stays independent. Reopen Display after a mode change.

## Backend actions

Open **Advanced** to search the Uke Control catalog by English or Turkish
description or by action ID. Use `--list-actions` to print the installed list
or `--start sensors.inventory` to open a particular action. The build checks
the 143 actions used by Uke Control Qt 1.84.0. The desktop exposes Stable and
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

Build from this directory alongside the Uke Control checkout. Install Rust,
Cargo, GTK 4.12+, libadwaita 1.5+, PAM and systemd development files, Bash,
Make and patch. The Fedora build uses the distribution Cargo registry.

`ui/src` contains the libadwaita application and session helpers. Device
providers live in `native/src`. The two crates share small system interfaces
in `shared`. The build prepares the Rust client and matching action catalog
from `../uke-control`. Set `CONTROL_SOURCE` to use a different checkout.

```sh
make
make check
tests/gui-smoke.sh build/uke-control-gtk
make srpm
```

For direct Cargo development run `make prepare` first. In a graphical session
run `cargo test --manifest-path ui/Cargo.toml -- --ignored` for the tool browser.

Run with `--read-only` to block changes. For a device-free rehearsal use
`--fixture ../uke-control/tests/fixtures/tui.json`. The simulation disables
all external tools. Review and terminal launch do not establish that the
device accepted an operation.

## Startup screen

Open **System and updates → Startup screen** or run
`uke-control-gtk --start splash`. Check the last system update and
preview the system-wide Plymouth preferences. Try the demonstration keyboard
with random taps. It keeps only a count. Time and thermal shutdown samples
use simulated values. Saving requires authorization.
The early startup screen changes when a new boot image includes these
preferences. Saving leaves both boot slots untouched. Recovery and bootloader
Fastboot require a separate confirmation and a supported Uke reboot helper.
