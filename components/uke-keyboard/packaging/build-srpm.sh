#!/usr/bin/env bash
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
output=$(realpath -m -- "${1:?Provide a directory for the source RPM}")
mkdir -p -- "$output"
name=uke-plasma-keyboard-rs
version=$(cat "$root/VERSION")
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
source_epoch=${SOURCE_DATE_EPOCH:-$(stat -c %Y "$root/VERSION")}
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
install -d "$work/sources"
cd -- "$root"

bash packaging/prepare-dictation-model.sh "$work/model/dictation" "${2:-}"
bash packaging/prepare-dictation-fixtures.sh "$work/model/dictation/fixtures" "${3:-}"
cargo vendor --locked "$work/vendor" >"$work/cargo-config.toml"
tar --sort=name --mtime="@$source_epoch" --owner=0 --group=0 --numeric-owner \
    --transform="s,^,$name-$version/," -I 'gzip -n' \
    -cf "$work/sources/$name-$version.tar.gz" \
    Cargo.toml Cargo.lock LICENSE VERSION build.rs examples packaging protocols qml src tests
tar --sort=name --mtime="@$source_epoch" --owner=0 --group=0 --numeric-owner \
    -C "$work" -I 'gzip -n' -cf "$work/sources/$name-$version-vendor.tar.gz" vendor
tar --sort=name --mtime="@$source_epoch" --owner=0 --group=0 --numeric-owner \
    -C "$work/model" -I 'gzip -n' -cf "$work/sources/$name-dictation-model.tar.gz" dictation

rpmbuild -bs --nodeps --target aarch64 \
    --define "_sourcedir $work/sources" --define "_srcrpmdir $output" \
    "packaging/$name.spec"
