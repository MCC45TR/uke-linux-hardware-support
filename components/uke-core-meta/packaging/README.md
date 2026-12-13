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
