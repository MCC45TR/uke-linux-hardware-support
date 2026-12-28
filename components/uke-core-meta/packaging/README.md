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

## Reproduce the Core Meta 1.11.2 splash update

Use the signed Core Meta 1.11.1 source RPM to replay this release.

```sh
make splash-srpm BASE_SRPM=/path/to/uke-core-meta-1.11.1-1.fc46.src.rpm \
    RPM_KEYDB=/path/to/dev-rpmdb outdir=/path/to/copr-rpms
```

Omit `RPM_KEYDB` if the default RPM database trusts the signing key.
The recipe verifies its parent and preserves all six outputs. It compares
an existing source RPM byte for byte and leaves the boot image unchanged.
