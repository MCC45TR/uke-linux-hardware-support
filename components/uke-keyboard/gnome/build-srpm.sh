#!/usr/bin/bash
# Build only from the matching verified dependency and dictation archives.
set -euo pipefail
umask 077
cd "$(dirname "$(realpath "$0")")/.."
top=$(realpath -m "${1:?RPM staging directory}")
deps=$(realpath "${2:?Verified vendor archive}")
models=$(realpath "${3:?Verified dictation archive}")
final="$HOME/Projeler/UKE/copr-rpms"
name=uke-gnome-keyboard-rs
version=$(rpmspec -q --srpm --qf '%{VERSION}' gnome/$name.spec)
export SOURCE_DATE_EPOCH=1798315200 TZ=UTC
mkdir -p "$top"/{SOURCES,SPECS,SRPMS} "$final"
work=$(mktemp -d "$top/input.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
echo "b9e6a753168047f18117f55e370afaff8c8bc67e53aaf84d276f93f59c08b81c  $deps" | sha256sum --strict -c -
echo "7ea5e9967d229a327cd824d702cc0a952603f0b6363147bfe98f84c2a1bb7d93  $models" | sha256sum --strict -c -
tar -xzf "$deps" -C "$work"
export CARGO_HOME=$work/cargo
mkdir "$CARGO_HOME"
printf '[source.crates-io]\nreplace-with="vendor"\n[source.vendor]\ndirectory="%s/vendor"\n' "$work" >"$CARGO_HOME/config.toml"
cargo metadata --all-features --manifest-path gnome/Cargo.toml --format-version=1 --frozen >"$work/metadata"
jq -er '.packages[]|select(.source!=null)|.manifest_path|split("/")|.[-2]|"vendor/"+.' "$work/metadata" | LC_ALL=C sort -u >"$work/paths"
if grep -E '^vendor/(qt|cxx|kwin)' "$work/paths"; then exit 1; fi
archive=(tar --sort=name --mtime="@$SOURCE_DATE_EPOCH" --owner=0 --group=0 --numeric-owner -I 'gzip -n')
"${archive[@]}" -cf "$top/SOURCES/$name-$version-vendor.tar.gz" -C "$work" -T "$work/paths"
"${archive[@]}" --transform="s,^,$name-$version/," -cf "$top/SOURCES/$name-$version.tar.gz" \
    LICENSE gnome/{Cargo.toml,Cargo.lock,README.md,src,tests,*.desktop} \
    gnome/extension/{*.js,metadata.json,schemas/*.xml} \
    src/{input,spelling,glide,gamepad,clipboard_share,physical_keyboard,suggestions,touchpad}.rs \
    src/static_laptop/{posture,motion}.rs src/spelling src/dictation packaging/verify-dictation.sh
cp --reflink=auto "$models" "$top/SOURCES/$name-dictation-model.tar.gz"
cp gnome/$name.spec "$top/SPECS/"
cd "$top"
sha256sum SOURCES/* SPECS/* >inputs.sha256
rpmspec --target aarch64 --define "_topdir $top" -P "SPECS/$name.spec" >expanded
rpmbuild -bs --target aarch64 --nodeps --define "_topdir $top" --define '_buildhost localhost' \
    --define 'use_source_date_epoch_as_buildtime 1' --define 'clamp_mtime_to_source_date_epoch 1' "SPECS/$name.spec"
file=$(rpmspec -q --srpm --qf '%{NAME}-%{VERSION}-%{RELEASE}.src.rpm' "SPECS/$name.spec")
cp --no-clobber --reflink=auto "SRPMS/$file" "$final/"
cmp "SRPMS/$file" "$final/$file"
rpmkeys --checksig --nosignature "$final/$file"
sha256sum "$final/$file" >srpm.sha256
cat srpm.sha256
