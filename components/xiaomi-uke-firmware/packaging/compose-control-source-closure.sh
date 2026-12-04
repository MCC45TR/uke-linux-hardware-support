#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C
umask 077

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL-SRPM NEW-OUTPUT\n' "$0" >&2
    exit 2
fi
assets=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output ]]
digest=$(sha256sum < "$parent")
case ${digest%% *} in
    847c2c9899b2aef05ff399428d3d52dff1aff35c4d6c9b60c38f6b157ec9e9d6)
        old_version=3.5.1
        version=3.5.2
        ;;
    c02d7f84ff50fbe21f11ce32f68b01b291c06ae4ced63babba93d00f14d7d9c9)
        old_version=3.7.0
        version=3.7.1
        ;;
    *) printf 'Unrecognized Control source archive.\n' >&2; exit 1 ;;
esac
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
mkdir "$work/sources"
rpm2cpio "$parent" | cpio -t --quiet |
    awk '{ sub(/^\.\//, ""); if ($0 !~ /^[A-Za-z0-9_.+-]+$/ || seen[$0]++) exit 1 }'
rpm2cpio "$parent" | (cd "$work/sources"; cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
archive=$work/sources/ukectl-rust-startup.tar.xz
spec=$work/sources/uke-control.spec
old_hash=$(sha256sum < "$archive")
old_hash=${old_hash%% *}
tar -xJf "$archive" -C "$work"
for manifest in Cargo.toml tools/fastrpc-integration/Cargo.toml tools/speaker-runtime/Cargo.toml; do
    file=$work/ukectl/$manifest
    test "$(grep -Ec '^version = "3\.(2\.2|4\.0|5\.1|7\.0)"$' "$file")" = 1
    sed -Ei "s/^version = \"3\.(2\.2|4\.0|5\.1|7\.0)\"\$/version = \"$version\"/" "$file"
done
if [[ $old_version == 3.5.1 ]]; then
    for source in \
        '4444c892b947532c1c243a70a3acde9c7968018d drm_abi' \
        '4444c892b947532c1c243a70a3acde9c7968018d display_cadence' \
        'd0ed55259c31eb3ef0b6b76fbd3256d0a462b9ca adreno_stats'; do
        read -r revision module <<< "$source"
        file=$work/ukectl/src/$module.rs
        [[ ! -e $file && ! -L $file ]]
        grep -Eq "^(pub )?mod $module;\$" "$work/ukectl/src/lib.rs"
        git -C "$assets" show "$revision:components/uke-control/ukectl/src/$module.rs" > "$file"
        test -s "$file"
    done
else
    patch --directory "$work/ukectl" --batch --forward --fuzz=0 -p1 < "$assets/control-iris-help.patch"
fi
tar --sort=name --mtime=@1796238000 --owner=0 --group=0 --numeric-owner \
    -cJf "$archive" -C "$work" ukectl
new_hash=$(sha256sum < "$archive")
new_hash=${new_hash%% *}
test "$(grep -Fc "$old_hash" "$spec")" = 1
test "$(grep -Fxc "%global uke_control_version $old_version" "$spec")" = 1
test "$(grep -Ec '^Requires(\(pre\))?: uke-firmware >= 3\.0\.304\.0-(20|21)$' "$spec")" = 2
sed -i \
    -e "s/$old_hash/$new_hash/" \
    -e "s/^%global uke_control_version $old_version\$/%global uke_control_version $version/" \
    -e 's/uke-firmware >= 3\.0\.304\.0-20$/uke-firmware >= 3.0.304.0-21/' \
    -e "/^%changelog\$/a * Wed Dec 02 2026 Uke Linux Maintainers - $version-1\\n- Qualify the complete native CLI in the firmware ownership transition.\\n" \
    "$spec"
[[ $(rpmspec --target aarch64 --define 'dist .fc46' -q --qf '%{NAME}-%{VERSION}-%{RELEASE}' "$spec") == uke-control-"$version"-1.fc46 ]]
mv -T -- "$work/sources" "$output"
