#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.3.13_SUBMITTED_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=0df996de6be766164f783bff4117144690532f31934403254889049168e78ac2
rust_hash=0631efa3c3eb975dc40d58a2e22ac3249bee72d1034623f13928342c906f20a8
printf '%s  %s\n' "$parent_hash" "$parent" | sha256sum -c --strict

work=$(mktemp -d)
packed=
cleanup() {
    find "$work" -depth -delete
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
install -m644 "$component/ukectl/Cargo.toml" "$work/archive/ukectl/Cargo.toml"
install -m644 "$component/ukectl/src/kernel_update/"{acceptance,entry,firmware,guard,health_watch,staging}.rs \
    "$work/archive/ukectl/src/kernel_update/"
install -m644 "$component/../uke-boot/src/units/uke-userdata-stage.service" "$work/SOURCES/"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r native _ < <(sha256sum "$archive")
read -r unit _ < <(sha256sum "$work/SOURCES/uke-userdata-stage.service")

awk -v prior="$rust_hash" -v native="$native" -v unit="$unit" '
    /^%global uke_control_version 3[.]3[.]13$/ {
        print "%global uke_control_version 3.3.14"
        version++; next
    }
    /^Source158:/ {
        print
        print "Source159: uke-userdata-stage.service"
        source_unit++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " native " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^install -Dm644 src\/units\/uke-userdata-accept[.]service / {
        print
        print "accept_unit=%{buildroot}%{_unitdir}/uke-userdata-accept.service"
        print "grep -Fxq Type=exec \"$accept_unit\""
        print "grep -Fxq TimeoutStartSec=120 \"$accept_unit\""
        print "sed -i -e s/^Type=exec$/Type=notify/ -e s/^TimeoutStartSec=120$/TimeoutStartSec=360/ -e \"/^Wants=/s/$/ uke-userdata-stage.service/\" \"$accept_unit\""
        print "echo " unit " \"%{SOURCE159}\" | sha256sum -c --strict"
        print "install -Dm644 %{SOURCE159} %{buildroot}%{_unitdir}/uke-userdata-stage.service"
        install_unit++; next
    }
    /for action in boot-watch fallback-watch fallback auto check-auto / {
        sub(/boot-watch /, "boot-watch boot-stage ")
        print
        action++; next
    }
    /grep -Fx .*boot-watch.*uke-userdata-accept[.]service$/ {
        print
        print "grep -Fx Type=notify %{buildroot}%{_unitdir}/uke-userdata-accept.service"
        print "grep -Fx TimeoutStartSec=360 %{buildroot}%{_unitdir}/uke-userdata-accept.service"
        print "grep -E \"^Wants=.* uke-userdata-stage[.]service$\" %{buildroot}%{_unitdir}/uke-userdata-accept.service"
        print "stage_unit=%{buildroot}%{_unitdir}/uke-userdata-stage.service"
        print "grep -Fx \"ExecStart=/usr/bin/uke-kernel-update boot-stage\" \"$stage_unit\""
        print "grep -Fx \"After=uke-userdata-accept.service\" \"$stage_unit\""
        print "grep -Fx \"Requisite=uke-userdata-accept.service\" \"$stage_unit\""
        print "if grep -Eq \"^(OnFailure|Restart)=\" \"$stage_unit\"; then exit 1; fi"
        test_unit++; next
    }
    /^\/usr\/lib\/systemd\/system\/uke-userdata-accept[.]service$/ {
        print
        print "%{_unitdir}/uke-userdata-stage.service"
        file_unit++; next
    }
    /^%changelog$/ {
        print
        print "* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.14-1"
        print "- Keep boot health monitoring active while kernel staging waits for sufficient power."
        print ""
        next
    }
    { print }
    END {
        if (version!=1 || source_unit!=1 || source_rust!=1 || install_unit!=1 ||
            action!=1 || test_unit!=1 || file_unit!=1) exit 1
    }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.3.14-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
