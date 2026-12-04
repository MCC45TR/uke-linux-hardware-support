#!/usr/bin/bash
set -Eeuo pipefail
export LC_ALL=C
umask 022

[[ $# == 2 ]] || exit 64
parent=$(realpath -e -- "$1")
out=$(realpath -m -- "$2")
here=$(cd -- "$(dirname -- "$0")" && pwd)
patch="$here/charge-helper-watch-parity.patch"
prior=9c84c106d8daa91854038db4f6cf9a8562ee848535bb54a8a24ad6a2db8f179c
printf '%s  %s\n' d38a0b2ca67c240c52e0d4edf17a07d0083bb850d38f5721eec0b4cc92903139 "$parent" \
    d9d3944cd177b625cb029892a35f8eaf23987eca12c99be573402ebfe4d4c231 "$patch" | sha256sum -c --strict
[[ ! -e $out && ! -L $out ]]
mkdir -m700 "$out"
mkdir "$out"/{SOURCES,SPECS,SRPMS,source}
rpm2cpio "$parent" | (cd "$out/SOURCES"; cpio -idm --quiet --no-absolute-filenames)
mv "$out/SOURCES/uke-control.spec" "$out/source/uke-control.spec"
archive="$out/SOURCES/ukectl-rust-startup.tar.xz"
printf '%s  %s\n' "$prior" "$archive" | sha256sum -c --strict
tar -xmpJf "$archive" -C "$out/source"
git -C "$out/source" apply --check --whitespace=error "$patch"
git -C "$out/source" apply --whitespace=error "$patch"
manifest="$out/source/ukectl/Cargo.toml"
test "$(grep -Fxc 'version = "3.29.0"' "$manifest")" = 1
sed -i 's/^version = "3[.]29[.]0"$/version = "3.29.1"/' "$manifest"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$out/source" ukectl
read -r current _ < <(sha256sum "$archive")
spec="$out/SPECS/uke-control.spec"
awk -v prior="$prior" -v current="$current" '
    $1 == "%global" && $2 == "uke_control_version" && $3 == "3.29.0" {
        print "%global uke_control_version 3.29.1"; versions++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"; pins++; next
    }
    /^\* Thu Dec 03 2026 Uke Linux Maintainers - 3[.]29[.]0-1$/ {
        print "* Thu Dec 03 2026 Uke Linux Maintainers - 3.29.1-1"
        print "- Verify the documented native charge watcher alongside the legacy helper contract."
        print ""; entries++
    }
    { print }
    END { if (versions!=1 || pins!=1 || entries!=1) exit 1; }
' "$out/source/uke-control.spec" > "$spec"
touch --date=@1796266490 "$spec" "$out"/SOURCES/*
(
    cd "$out"
    rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
        --define 'use_source_date_epoch_as_buildtime 1' --define '_topdir .' SPECS/uke-control.spec
)
rpm="$out/SRPMS/uke-control-3.29.1-1.fc46.src.rpm"
test "$(rpm -qp --qf '%{NAME} %{VERSION}-%{RELEASE}' "$rpm")" = 'uke-control 3.29.1-1.fc46'
sha256sum "$rpm"
