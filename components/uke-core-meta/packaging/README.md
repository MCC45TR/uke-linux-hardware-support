# Core Meta video source on Fedora Rawhide

From the repository root, use the signed
[Core Meta 1.3.1 source RPM](https://download.copr.fedorainfracloud.org/results/mcc45tr/uke-linux-unstable/fedora-rawhide-aarch64/11448843-uke-core-meta/uke-core-meta-1.3.1-1.fc46.src.rpm)
from the Rawhide AArch64 build. Verify the signature with the trusted
`mcc45tr/uke-linux-unstable` project key before assembly.

```sh
base="$PWD/uke-core-meta-1.3.1-1.fc46.src.rpm"
rpmkeys --checksig "$base"
make -C components/uke-core-meta uhd-srpm BASE_SRPM="$base" outdir="$PWD/build"
```

The `build/uhd` directory must be new. The script checks the exact input
SHA-256, applies the cumulative spec changes without fuzz and writes the
source package under `build/uhd/SRPMS`. Use `uhd-srpm` for the current
integrated package. The older `srpm` target replays the console selection.

The ARM64 build uses the retained video integration source, rebuilds the
driver and checks the other signed video paths. The packaged launcher is
opt-in. Its checks use a temporary desktop tree with no browser session.
Keep the existing Core Meta package family and the original Google browser.

## Kernel package retention

Core Meta 1.5.1 registers a one-shot cleanup after the userdata staging
service finishes successfully. It handles the Dev main/core RPM pairs
only on an accepted Uke userdata boot. It protects both slots, the
separate GRUB fallback and newer installed candidates. If slot ownership,
rollback state, EFI configuration or DNF actions cannot be verified,
it leaves the installed packages in place. There is no cleanup during
package installation.

Use `sudo /usr/libexec/uke-kernel-retention --preview` to inspect the
transaction without applying it. Check the result of the automatic run
with `journalctl -u uke-kernel-retention.service`.

## Core Meta 1.12.0 video update

For historical builds, use the video tests from revision `9a4aeae2`.

Use the signed Fedora Rawhide AArch64 source RPM from
[Dev build 11600728](https://copr.fedorainfracloud.org/coprs/build/11600728/).
The input must match Core Meta 1.11.2 exactly. The optional RPM_KEYDB
directory must already trust the Dev signing key.

```sh
make -C components/uke-core-meta iris-srpm \
    BASE_SRPM="$PWD/uke-core-meta-1.11.2-1.fc46.src.rpm" \
    RPM_KEYDB="$trusted_db" outdir="$out"
```

The target preserves the signed parent’s desktop, early boot and firmware
inputs. The driver checks include simulated V4L2 queues and do not access
a graphics or video device.

## Chrome casting controls in Core Meta 1.13.0

Use the signed Rawhide AArch64 Core Meta 1.12.0 source from Dev build
11600882. The optional RPM key database must trust the Dev signing key.

```sh
make -C components/uke-core-meta chrome-cast-srpm \
    BASE_SRPM="$PWD/uke-core-meta-1.12.0-1.fc46.src.rpm" \
    RPM_KEYDB="$trusted_db" outdir="$out"
```

Only the launcher, its tests and the package metadata change. The checks
use a temporary Chrome policy directory and desktop files.

## Ordered Iris capture in Core Meta 1.14.0

Use the signed Fedora Rawhide AArch64 source from
[Dev build 11601419](https://copr.fedorainfracloud.org/coprs/build/11601419/).
The optional RPM database must trust the Dev signing key.

```sh
make -C components/uke-core-meta iris-capture-srpm \
    BASE_SRPM="$PWD/uke-core-meta-1.13.0-1.fc46.src.rpm" \
    RPM_KEYDB="$trusted_db" outdir="$out"
```

The existing VA driver handles eligible 4K AVC and HEVC output buffers.
The build checks use memory-backed queues and require no display or camera.
The desktop launcher and Chrome policy controls are unchanged.

## Iris encoder packets in Core Meta 1.15.0

Use the signed Rawhide AArch64 source RPM from
[Dev build 11601700](https://copr.fedorainfracloud.org/coprs/build/11601700/).
The RPM database must trust the Dev signing key.

```sh
make -C components/uke-core-meta iris-packets-srpm \
    BASE_SRPM="$PWD/uke-core-meta-1.14.0-1.fc46.src.rpm" \
    RPM_KEYDB="$trusted_db" outdir="$out"
```

The existing Core Meta driver shares compatible coded buffers for 4K
AVC and HEVC. Its queue and upload checks run without video hardware.

### Kernel retention in Core Meta 1.15.1

Run `make retention-srpm BASE_SRPM=/path/to/signed-1.15.0.src.rpm RPM_KEYDB=/path/to/dev-rpmdb outdir=/path/to/output`.
The existing staging service runs cleanup after a verified userdata boot.
Use `sudo /usr/libexec/uke-kernel-retention --preview` to review the offline
DNF transaction. Dev keeps both slots, recovery pairs, the latest legacy
ABI per base, the running release, two predecessors and all newer versions.
Unknown layouts, incomplete package sets and unexpected transactions stop
cleanup. Stable kernels and rescue images stay outside the removal set.

## Reproduce the Core Meta 1.11.2 splash update

Use the signed Core Meta 1.11.1 source RPM to replay this release.

```sh
make splash-srpm BASE_SRPM=/path/to/uke-core-meta-1.11.1-1.fc46.src.rpm \
    RPM_KEYDB=/path/to/dev-rpmdb outdir=/path/to/copr-rpms
```

Omit `RPM_KEYDB` if the default RPM database trusts the signing key.
The recipe verifies its parent and preserves all six outputs. It compares
an existing source RPM byte for byte and leaves the boot image unchanged.

## Video activity in Core Meta 1.15.4

Rebuild from the signed Dev source RPM for Core Meta 1.15.3.

```sh
make video-activity-srpm BASE_SRPM=/path/to/uke-core-meta-1.15.3-1.fc46.src.rpm \
    RPM_KEYDB=/path/to/dev-rpmdb outdir=/path/to/copr-rpms
```

The VA driver stops polling after playback pauses. The build checks
pause, resume and retry behavior on a private session bus. The video
service and its power policy keep their existing interfaces.

### Core Meta 1.16.0

Run `prepare-vp9-direct.sh SIGNED_1.15.8_SRPM OUTPUT_DIR [RPM_DB]` with
the signed source from Dev build 11622226. The recipe applies 0022 after
the VA format fixes in 0021. It runs the VP9 layout tests and enables
`--vp9-direct` in the capture fixture. Earlier recipes keep the UHD suite.

### Core Meta 1.17.0

Run `prepare-ordered-nv12.sh SIGNED_1.16.0_SRPM OUTPUT_DIR [RPM_DB]` with
the signed source from Dev build 11643126. Patch 0023 reuses the NV12
layout checks from 0022 for ordered AVC and HEVC. The capture test runs
with `--ordered-direct` to cover both VP9 and H.26x, including fallback
when either display delay control cannot confirm decode order.
