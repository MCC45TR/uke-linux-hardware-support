#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
[[ $# == 1 && -f $1 ]]
spec=$1
projected=$(mktemp)
trap 'rm -f -- "$projected"' EXIT
awk '
/^Source9001:|^# UKE_SPEAKER_DISCOVERY/ { duplicate=1; exit 1 }
/^%description$/ {
    descriptions++
    print "# UKE_SPEAKER_DISCOVERY"
    print "Source9001: uke-control-speaker-discovery.tar.xz"
    print "BuildRequires: umockdev"
}
/^%check$/ {
    checks++
    print "speaker_discovery=%{_builddir}/uke-control-speaker-discovery"
    print "mkdir -p \"$speaker_discovery\""
    print "tar -xJf %{SOURCE9001} -C \"$speaker_discovery\""
    print "bash \"$speaker_discovery/install.sh\" %{buildroot}"
    print
    print "bash %{_builddir}/uke-control-speaker-discovery/check.sh %{buildroot}"
    next
}
/^\/usr\/lib\/systemd\/system\/uke-speaker-provision@.service$/ {
    files++
    print "/usr/lib/udev/rules.d/99-uke-speaker-discovery.rules"
    print "/usr/lib/systemd/system/uke-speaker-discovery@.service"
    print "/usr/libexec/uke-control/uke-speaker-discovery"
}
{ print }
END {
    if (duplicate || descriptions!=1 || checks!=1 || files!=1) exit 1
}
' "$spec" > "$projected"
cat "$projected" > "$spec"
