#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.10.0_PREPARED_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=3c246bed481bc6f6af28df4fdf544abd418261747a9f659b7067c3e61ffcdb37
rust_hash=84eef864e37ffac72b23f434022937bffed769429c3ae047ddfd828dd283b924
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
tar -xJf "$archive" -C "$work/archive"
native=$work/archive/ukectl
git -C "$component" show --format= bf0b5b3300995083d1db448b6a3bd364bf1a08ef -- ':(top)components/uke-control/ukectl/src/diagnostic.rs' |
    (cd "$work/archive"; git apply -p3)
awk '$0 == "version = \"3.10.0\"" { sub(/3[.]10[.]0/, "3.11.0"); found++ }
     { print } END { if (found!=1) exit 1 }' "$native/Cargo.toml" > "$native/Cargo.toml.tmp"
mv -- "$native/Cargo.toml.tmp" "$native/Cargo.toml"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r updated_hash _ < <(sha256sum "$archive")

(
    cd "$work/SPECS"
    git apply "$component/packaging/kwin-fallback-spec.patch"
    git apply "$component/packaging/fex-vulkan-spec.patch"
)
new_sources=(
    "$component/src/uke-kwin-fallback"
    "$component/tests/kwin-fallback.sh"
    "$component/src/uke-fex-vulkan"
    "$component/src/fex-native-vulkan.json"
    "$component/docs/guides/fex-vulkan.md"
)
for input in "${new_sources[@]}"; do
    target="$work/SOURCES/${input##*/}"
    [[ ! -e $target && ! -L $target ]]
    install -m644 "$input" "$target"
    touch --date="@$epoch" "$target"
done
awk -v prior="$rust_hash" -v current="$updated_hash" '
    /^%global uke_control_version 3[.]10[.]0$/ {
        print "%global uke_control_version 3.11.0"
        version++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^%changelog$/ {
        print
        print "* Thu Dec 03 2026 Uke Linux Maintainers - 3.11.0-1"
        print "- Add a reversible KWin direct scanout fallback for the next compositor start."
        print "- Add an opt-in guest Turnip profile for x86-64 Wayland applications in Fedora FEX."
        print ""
        changelog++; next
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
install -m644 "$work/SRPMS/uke-control-3.11.0-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
