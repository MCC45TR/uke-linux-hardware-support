#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Run on the build PC with the parent SRPM sources already staged.
set -euo pipefail
test "$#" = 3 || { echo "usage: prepare.sh PARENT_SPEC SOURCES NEW_SPEC" >&2; exit 2; }
parent=$(realpath "$1")
sources=$(realpath "$2")
spec=$(realpath -m "$3")
test "$spec" != "$parent"
cd "$(dirname "$0")"
grep -Fxq '%global uke_control_version 3.75.1' "$parent"
! grep -q '^Source9915:' "$parent" || exit 1
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
dest="$work/immersive"
mkdir "$dest"
cp -r Cargo.toml Cargo.lock src "$dest"
cargo vendor --offline --locked "$dest/vendor" > /dev/null
node vendor-paths.mjs "$dest"
# Include normalized manifests as well as the original notices.
mkdir "$dest/licenses"
for crate in "$dest"/vendor/*; do
    for item in "$crate"/{LICENSE,NOTICE,COPYING,UNLICENSE}*; do
        test -f "$item" || continue
        install -Dm644 "$item" "$dest/licenses/$(basename "$crate")/$(basename "$item")"
    done
done
cp ../src/speaker_preflight.rs "$dest/"
sed -n '/^    if words.first().is_some_and(|word| word == "media") {$/,/^    }$/p' ../src/bin/ukectl-cli/main.rs > "$dest/dispatch"
grep '^    ("media",' ../src/help.rs > "$dest/help"
test -s "$dest/dispatch"
# Lock path sources without ever consulting an external registry.
mkdir "$work/empty"
CARGO_HOME="$work/empty" cargo generate-lockfile --offline --manifest-path "$dest/Cargo.toml"
archive=uke-control-local-media.tar.xz
tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner --mode=u+rwX,go+rX -C "$work" -cJf "$work/$archive" immersive
install -m644 "$work/$archive" "$sources/$archive"
digest=$(sha256sum "$sources/$archive" | cut -d' ' -f1)
awk -v digest="$digest" -v archive="$archive" -f core-spec.awk "$parent" > "$work/output"
install -m644 "$work/output" "$spec"
