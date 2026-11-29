#!/usr/bin/env bash
# Extend the assembled Control payload. The release producer sets the next version.
set -Eeuo pipefail
[[ $# == 1 ]]
spec=$1
staged=$(mktemp)
trap 'rm -f "$staged"' EXIT
awk '
/^Source9000:|^# UKE_JOURNAL_BOOT_ORDER/ { duplicate=1; exit 1 }
/^%description$/ {
    description++
    print "# UKE_JOURNAL_BOOT_ORDER"
    print "Source9000: uke-control-journal-boot-order.tar.xz"
}
/^%check$/ {
    checks++
    print "journal_order=%{_builddir}/uke-control-journal-boot-order"
    print "mkdir -p \"$journal_order\""
    print "tar -xJf %{SOURCE9000} -C \"$journal_order\""
    print "bash \"$journal_order/install.sh\" %{buildroot}"
    print
    print "test \"$(readlink %{buildroot}/usr/lib/systemd/system/sysinit.target.wants/uke-clock-restore.service)\" = ../uke-clock-restore.service"
    print "cmp %{_builddir}/uke-control-journal-boot-order/uke-clock-restore.service %{buildroot}/usr/lib/systemd/system/uke-clock-restore.service"
    next
}
/^cmp .*uke-control-boot-startup\/75-uke-clock-floor[.]conf / {
    clock_check++
    sub(/uke-control-boot-startup/, "uke-control-journal-boot-order")
}
/^\/usr\/lib\/systemd\/system\/chronyd.service.d\/75-uke-clock-floor[.]conf$/ {
    files++
    print "/usr/lib/systemd/system/uke-clock-restore.service"
    print "/usr/lib/systemd/system/sysinit.target.wants/uke-clock-restore.service"
}
{ print }
END {
    if (duplicate || description!=1 || checks!=1 || clock_check!=1 || files!=1) exit 1
}
' "$spec" >"$staged"
cat "$staged" >"$spec"
