#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C
umask 077

if [[ $# != 5 ]]; then
    printf 'Usage: %s FIRMWARE-SRPM PROFILES-SRPM OEM-SRPM CONTROL-SRPM NEW-OUTPUT\n' "$0" >&2
    exit 2
fi
assets=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
output=$(realpath -m -- "$5")
[[ ! -e $output && ! -L $output ]]

extract() {
    local input=$1 expected=$2 target=$3
    printf '%s  %s\n' "$expected" "$input" | sha256sum -c --strict --quiet
    mkdir -p -- "$target"
    rpm2cpio "$input" | cpio -t --quiet |
        awk '{ sub(/^\.\//, ""); if ($0 !~ /^[A-Za-z0-9_.+-]+$/ || seen[$0]++) exit 1 }'
    rpm2cpio "$input" | (cd "$target"; cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
}

work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
extract "$1" 301d9051f2f5c3a0194899d44c8047024c0b49900ec930d812a6cb2b682e4049 "$work/firmware"
extract "$2" b9b538dfbcb86639903ecc9ac19ba69e812bc8a81ae6f86d99f0d67284c5ca67 "$work/profiles"
extract "$3" 3f34fca9826cf55f0079f5d42c2ee866c284f11b2826fbf151fc55a9b861a318 "$work/oem"
extract "$4" ef811d990b235454d06e4bb0568c114f80efaf3854bcda4dcbc58b76db193710 "$work/control"

profiles=$work/uke-firmware-profiles-runtime
mkdir -p "$profiles"/{src,manifests}
install -m755 "$work/profiles/firmware-profile.sh" "$profiles/src/"
install -m644 "$work/profiles/os4-firmware-profile.json" "$profiles/manifests/"
install -m644 "$work/profiles/"{firmware-profile-test.sh,firmware-profiles.md,uke-firmware-auto.service,uke-ssc-os4-profile.conf,LICENSE} "$profiles/"
sed -i '/^ConditionPathExists=!\/etc\/uke\/firmware-use-packaged$/a ConditionPathExists=/etc/uke/firmware-auto-enabled' "$profiles/uke-firmware-auto.service"

tar -xJf "$work/oem/uke-oem-resources-1.0.0.tar.xz" -C "$work"
oem=$work/uke-oem-resources-1.0.0
sed -i '/^ConditionFirmware=/a ConditionPathExists=/etc/uke/oem-resources-enabled' "$oem/packaging/uke-oem-resources.service"

# Retain the native helper shipped in Control, including its OS4 source patch.
# Its isolated runtime requires libc, libcrypto and JSON only.
tar -xJf "$work/control/ukectl-rust-startup.tar.xz" -C "$work"
git -C "$work/ukectl" apply --whitespace=error "$work/control/uke-control-os4-stock-firmware.patch"
pogo=$work/uke-cdsp-pogo-runtime
mkdir -p "$pogo/src/"{bin,install_profile}
cp -a "$work/ukectl/src/"{managed_firmware,managed_firmware.rs,block.rs,process.rs,sha256.rs} "$pogo/src/"
cp "$work/ukectl/src/bin/uke-cdsp-pogo-firmware.rs" "$pogo/src/bin/"
cat > "$pogo/Cargo.toml" <<'EOF'
[package]
name = "ukectl"
version = "3.5.0"
edition = "2021"
publish = false
license = "MIT"

[dependencies]
libc = "0.2"
serde_json = { version = "1", features = ["float_roundtrip", "preserve_order"] }
EOF
cat > "$pogo/src/lib.rs" <<'EOF'
// SPDX-License-Identifier: MIT
mod block;
mod install_profile {
    pub(crate) mod stored;
}
pub mod managed_firmware;
mod process;
mod sha256;
EOF
# Keep the protected Directory and TemporaryFile functions used by Iris. The
# remaining stored-profile methods belong to installation policy in Control.
awk '
    /^use super::\{Filesystem, Profile\};$/ { next }
    /^    pub\(super\) fn profile\(/ { print "}"; found=1; exit }
    { print }
    END { if (!found) exit 1 }
' "$work/ukectl/src/install_profile/stored.rs" > "$pogo/src/install_profile/stored.rs"
tar -xJf "$work/control/uke-managed-firmware-normal735-runtime.tar.xz" -C "$work"
mkdir "$work/pogo-source"
rpm2cpio "$work/uke-cdsp-pogo-firmware-0.2-14.fc46.src.rpm" |
    (cd "$work/pogo-source"; cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
tar -xOzf "$work/pogo-source/uke-cdsp-pogo-firmware-0.2.tar.gz" --wildcards '*/uke-cdsp-pogo-firmware/README.md' > "$pogo/README.md"
install -m644 "$assets/../../../LICENSE" "$pogo/LICENSE"

pack() {
    tar --sort=name --mtime=@1796238000 --owner=0 --group=0 --numeric-owner \
        -cJf "$work/firmware/$1.tar.xz" -C "$work" "$1"
}
pack uke-firmware-profiles-runtime
pack uke-oem-resources-1.0.0
pack uke-cdsp-pogo-runtime
patch --directory "$work/firmware" --batch --forward --fuzz=0 -p1 < "$assets/firmware-19-to-20.patch"
patch --directory "$work/firmware" --batch --forward --fuzz=0 -p1 < "$assets/firmware-20-to-21.patch"
patch --directory "$work/control" --batch --forward --fuzz=0 -p1 < "$assets/control-firmware-ownership.patch"

mkdir -- "$output"
mv -- "$work/firmware" "$work/control" "$output/"
