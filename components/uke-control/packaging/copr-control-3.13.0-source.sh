#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.12.0_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=045c63923ec27370b912d6bc19384536e6fdcf5cc5bec9391d0d32c2ce435c4f
rust_hash=4b112fea5d55a23322d080f2580e7bed477306cde06fb38fd1eee91c14d81a21
epoch=1796256000
printf '%s  %s\n' "$parent_hash" "$parent" | sha256sum -c --strict

work=$(mktemp -d)
packed=
cleanup() {
    find "$work" -xdev -depth -delete
    if [[ -n $packed ]]; then unlink -- "$packed"; fi
}
trap cleanup EXIT
mkdir -p "$work"/{SOURCES,SPECS,SRPMS,archive}
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio -idm --quiet --no-absolute-filenames)
archive=$work/SOURCES/ukectl-rust-startup.tar.xz
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$rust_hash" "$archive" | sha256sum -c --strict
tar -xmJf "$archive" -C "$work/archive"

for change in 50e4531be4ba80f16581216ad5bfbf33f39df7c0 0ec2889d9f70ee59cc175b8e3c4c1704e3b0c959; do
    git -C "$component" show --format= --unified=1 "$change" -- ':(top)components/uke-control/ukectl' |
        (cd "$work/archive"; git apply -p3)
done
manifest=$work/archive/ukectl/Cargo.toml
[[ $(grep -Fxc 'version = "3.12.0"' "$manifest") == 1 ]]
sed -i 's/^version = "3[.]12[.]0"$/version = "3.13.0"/' "$manifest"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r updated_hash _ < <(sha256sum "$archive")

(cd "$work/SPECS"; git apply "$component/packaging/zram-recompression-spec.patch")
for input in src/uke-zram-recompress tests/zram-recompression.sh docs/guides/zram-recompression.md; do
    target="$work/SOURCES/${input##*/}"
    [[ ! -e $target && ! -L $target ]]
    install -m644 "$component/$input" "$target"
    touch --date="@$epoch" "$target"
done

(
    cd "$work/SOURCES"
    sha256sum -c --strict <<'EOF'
95ca2ea6c2d5680a8acbe8ee135240628e282cbc87ed151619fa2d346fe6856d  uke-fex-vulkan
b45970c529c7b93c8e069c775b365dca1e8baacb2dbd7a2f59525d972cc5834c  fex-vulkan.md
3d13dc7120a2660644445582947cb9e5e547233c5a5e40174111be1f513b90aa  fex-native-vulkan.json
EOF
)
install -m644 "$component/src/uke-fex-vulkan" "$work/SOURCES/uke-fex-vulkan"
install -m644 "$component/docs/guides/fex-vulkan.md" "$work/SOURCES/fex-vulkan.md"
(
    cd "$work/SOURCES"
    sha256sum -c --strict <<'EOF'
23f12b8a76d834f12df55a6798bc3923334c423801a39cb819aedd66bebcf134  uke-fex-vulkan
620f8be8c1c04020b791c03e266e23bcfd8ec58dd4021633dafad52120834cce  fex-vulkan.md
EOF
)
touch --date="@$epoch" "$work/SOURCES/uke-fex-vulkan" "$work/SOURCES/fex-vulkan.md"

awk -v prior="$rust_hash" -v current="$updated_hash" '
    $1 == "%global" && $2 == "uke_control_version" && $3 == "3.12.0" {
        print "%global uke_control_version 3.13.0"; version++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^\* Thu Dec 03 2026 Uke Linux Maintainers - 3[.]12[.]0-1$/ {
        print "* Thu Dec 03 2026 Uke Linux Maintainers - 3.13.0-1"
        print "- Select anonymous large page policy for an application."
        print "- Offer a bounded one-shot zram recompression profile."
        print "- Launch Wine Direct3D 11 with the Fedora FEX Vulkan profile."
        print "- Record selected PipeWire audio with Iris video."
        print ""; changelog++
    }
    { print }
    END { if (version!=1 || source_rust!=1 || changelog!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
touch --date="@$epoch" "$spec" "$archive"

(
    cd "$work"
    rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
        --define 'use_source_date_epoch_as_buildtime 1' --define '_topdir .' SPECS/uke-control.spec
)
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.13.0-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
