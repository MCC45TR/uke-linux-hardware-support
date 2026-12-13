#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s SIGNED_CONTROL_2.23.6_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
repo=$(git -C "$packaging" rev-parse --show-toplevel)
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]

parent_hash=ee23496e353ae28ab245adfaabc0034023e1ab4004269fcef2a7d6553d70c753
parent_spec_hash=ff4d67b0947928a96bf584c5a5f01a65e0ef6e6d2b68ea51cf03cc26ee1c2344
source_revision=74d9a69b08fcf704b3ff68e995b42bd5d429454d
source_hash=f8e9901d20f6f3eaf880ae1b1b79279198a02b799c6795f125885da22abfd5b7
motion_patch_hash=4f16cc035cce4fb49103ffdaa2afc0e1df4cff0dd0c041be33fc4be4d2da3e56
key_fingerprint=2204a661ea630a5303500085538797e72a3e4eca

work=$(mktemp -d)
packed=
trap 'rm -rf -- "$work"; if [[ -n $packed ]]; then rm -f -- "$packed"; fi' EXIT
mkdir "$work"/{rpmdb,SOURCES,SPECS,SRPMS}
printf '%s  %s\n' "$parent_hash" "$parent" | sha256sum -c --strict --quiet
rpmkeys --dbpath "$work/rpmdb" --import "$repo/packaging/families/control-gui/copr-public-key.asc"
rpmkeys --dbpath "$work/rpmdb" --checksig -v "$parent" > "$work/signature"
[[ $(grep -Fc "$key_fingerprint: OK" "$work/signature") == 2 ]]
parent_identity=$(rpm --dbpath "$work/rpmdb" -qp --qf '%{NAME}-%{VERSION}-%{RELEASE}.%{ARCH} %{SOURCEPACKAGE}' "$parent")
[[ $parent_identity == 'uke-control-2.23.6-1.fc46.aarch64 1' ]]
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
mv -- "$work/SOURCES/uke-control.spec" "$work/parent.spec"
rm -- "$work/SOURCES/uke-media-efficiency.tar.xz"

archive=$work/SOURCES/ukectl-rust-startup.tar.xz
git -C "$repo" archive --format=tar --prefix=ukectl/ --mtime=@1795987040 \
    "$source_revision:components/uke-control/ukectl" | xz -6 -T1 > "$archive"
printf '%s  %s\n' "$source_hash" "$archive" "$motion_patch_hash" "$packaging/motion-control-rpm.patch" |
    sha256sum -c --strict --quiet
install -m644 "$packaging/motion-control-rpm.patch" "$work/SOURCES/motion-tui-integration.patch"
bash "$packaging/retire-control-client-sdk.sh" "$work/parent.spec" "$parent_spec_hash" "$source_hash" 3.0.0 \
    > "$work/SPECS/uke-control.spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$work/SPECS/uke-control.spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.0.0-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
