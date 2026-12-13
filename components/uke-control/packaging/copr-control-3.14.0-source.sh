#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.13.0_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=1d8f77bd7b8857b9c9d4dcc8c89592248553f1ffec394255eaee67213251b133
rust_hash=7e7e5bb2b8846ac30f36b7b24aac87e1525d65e4b38b261e13aa1b9f10dd8e3d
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

for change in 7bd9918a4db1d77812c388a322fac7ef2d4efe83 45bdb6c6ae1436b6df1f77a40f3cc612df00db2d; do
    git -C "$component" show --format= --unified=1 "$change" -- ':(top)components/uke-control/ukectl' |
        (cd "$work/archive"; git apply -p3)
done
manifest=$work/archive/ukectl/Cargo.toml
[[ $(grep -Fxc 'version = "3.13.0"' "$manifest") == 1 ]]
sed -i 's/^version = "3[.]13[.]0"$/version = "3.14.0"/' "$manifest"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r updated_hash _ < <(sha256sum "$archive")

(cd "$work/SPECS"; git apply "$component/packaging/damon-cold-spec.patch")
for input in src/uke-damon-cold tests/damon-cold.sh docs/guides/damon-cold.md; do
    target="$work/SOURCES/${input##*/}"
    [[ ! -e $target && ! -L $target ]]
    install -m644 "$component/$input" "$target"
    touch --date="@$epoch" "$target"
done

fex=$work/SOURCES/uke-fex-vulkan
printf '%s  %s\n' 23f12b8a76d834f12df55a6798bc3923334c423801a39cb819aedd66bebcf134 "$fex" |
    sha256sum -c --strict
install -m644 "$component/src/uke-fex-vulkan" "$fex"
printf '%s  %s\n' 18663ea0f6a2e7b9026ff04954779a13e3e94fd3feaef5463972568a4f411880 "$fex" |
    sha256sum -c --strict
touch --date="@$epoch" "$fex"

awk -v prior="$rust_hash" -v current="$updated_hash" '
    $1 == "%global" && $2 == "uke_control_version" && $3 == "3.13.0" {
        print "%global uke_control_version 3.14.0"; version++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^\* Thu Dec 03 2026 Uke Linux Maintainers - 3[.]13[.]0-1$/ {
        print "* Thu Dec 03 2026 Uke Linux Maintainers - 3.14.0-1"
        print "- Bound application startup utilization hints to a temporary user service."
        print "- Send Iris H.264 to a local RTP consumer while recording."
        print "- Offer bounded DAMON cold advice for a private file mapping."
        print "- Resolve Fedora Wine alternatives inside the FEX guest."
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
install -m644 "$work/SRPMS/uke-control-3.14.0-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
