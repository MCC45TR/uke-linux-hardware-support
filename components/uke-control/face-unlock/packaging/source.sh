#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
export LC_ALL=C

if [[ $# != 5 || ! -f $1 || ! -d $2 || ! -d $3 || ! -d $4 || ! $5 =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    printf 'Usage: %s SIGNED_PARENT_SRPM SIGNING_RPMDB MODEL_DIR NEW_OUTPUT_DIR VERSION\n' "$0" >&2
    exit 2
fi
parent=$(realpath -- "$1")
trust=$(realpath -- "$2")
models=$(realpath -- "$3")
output=$(realpath -- "$4")
version=$5
source=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
key=2204a661ea630a5303500085538797e72a3e4eca
rpmkeys --dbpath "$trust" --checksig --verbose "$parent" |
    awk -v key="$key" 'index($0, key ": OK") {++ok} END {exit ok < 2}'
[[ $(rpm -qp --dbpath "$trust" --qf '%{NAME}:%{SOURCEPACKAGE}' "$parent") == uke-control:1 ]]
start_version=$(rpm -qp --dbpath "$trust" --qf '%{VERSION}' "$parent")
IFS=. read -r major minor patch <<< "$start_version"
[[ $version == "$major.$((minor + 1)).0" ]]
[[ -z $(find "$output" -mindepth 1 -maxdepth 1 -print -quit) ]]

top=$output/rpm
mkdir -p "$top"/{SOURCES,SPECS,SRPMS} "$output/payload/models"
(cd "$top/SOURCES" && rpm2cpio "$parent" | cpio --quiet -idm)
mv -- "$top/SOURCES/uke-control.spec" "$output/parent.spec"
cp -RL -- "$source"/{Makefile,README.md,src,packaging} "$output/payload/"
while IFS=$'\t' read -r digest name _; do
    install -m0644 "$models/$name" "$output/payload/models/$name"
    printf '%s  models/%s\n' "$digest" "$name"
done < "$source/packaging/model-sources.tsv" > "$output/payload/models/SHA256SUMS"
(cd "$output/payload" && sha256sum -c --strict models/SHA256SUMS)
epoch=$(rpm -qp --dbpath "$trust" --qf '%{BUILDTIME}' "$parent")
archive=$top/SOURCES/uke-control-face-unlock.tar.xz
tar -C "$output/payload" --sort=name --mtime="@$epoch" --owner=0 --group=0 --numeric-owner -cJf "$archive" .
read -r digest _ < <(sha256sum "$archive")
awk -v source_sha="$digest" -v version="$version" -v date="$(date -u '+%a %b %d %Y')" \
    -f "$source/packaging/core-spec.awk" "$output/parent.spec" > "$top/SPECS/uke-control.spec"
dist=$(rpm -qp --dbpath "$trust" --qf '%{RELEASE}' "$parent")
rpmbuild -bs --define "_topdir $top" --define "dist ${dist#1}" --define "use_source_date_epoch_as_buildtime 1" \
    --define "_source_date_epoch_from_changelog 1" "$top/SPECS/uke-control.spec"
