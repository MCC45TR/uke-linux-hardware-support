#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Host-only. No device, journal, system bus, network or privileges needed.
set -euo pipefail
export LC_ALL=C
umask 077
cd -- "$(dirname -- "$0")"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
bash -n collect.sh
bash -n report.sh
source ./collect.sh

fail() { echo "device-health test failed: $1" >&2; exit 1; }
field() {
    gawk -F '\t' -v k="$2" -v v="$3" '$1 == k { if ($2==v) ++ok; ++n }
        END { exit !(n==1 && ok==1) }' "$1" || fail "$2"
}
absent() {
    if grep -qF -- "$2" "$1"; then fail "unexpected field or private data"; fi
}
rejects() {
    if bash report.sh "$@" > "$tmp/out" 2> "$tmp/err"; then fail "unexpected success"; fi
    [[ ! -s $tmp/out ]] || fail "partial report"
    absent "$tmp/err" PRIVATE
}

# Fail closed both as a file and when streamed into bash -s.
if bash collect.sh invalid invalid > "$tmp/gate"; then fail guard; fi
field "$tmp/gate" abort release
if bash -s -- 7.4.0-1-senemos-development invalid < collect.sh > "$tmp/gate"; then fail stdin; fi
field "$tmp/gate" abort identity
absent "$tmp/gate" complete

# Exercise both guards without contacting a device, even in a minimal CI image.
staged_receipt() (
    local calls=0 limit=$1
    guard() { (( ++calls <= limit )) || abort boot; }
    prerequisites() { :; }
    getconf() { echo 100; }
    battery_sample() { :; }
    sample_stream() { emit index 0; emit begin_cs 200; emit end_cs 207; }
    snapshot() { :; }
    uptime_stamp() { emit "$1" 220; }
    main 7.4.0-1-senemos-development abcdef0123456789
)
staged_receipt 2 > "$tmp/gate"
absent "$tmp/gate" abcdef0123456789
field "$tmp/gate" complete 1
if staged_receipt 1 > "$tmp/gate"; then fail "postflight"; fi
field "$tmp/gate" abort boot
absent "$tmp/gate" complete

# Exercise the actual JSON projection and classifier with synthetic rows.
journal_fixture() (
    timeout() { cat; }
    journal "$@"
)
{
    for i in 3 4 5 6 7; do
        printf '1000001\tSANITY CHECK: Unexpected variation in SYS_ID_AA64MMFR1_EL1. Boot CPU: 0xfabcdef000000001, CPU%d: 0xfabcdef001000001\n' "$i"
    done
    printf '%s\t%s\n' \
       2000002 'SANITY CHECK: Unexpected variation in SYS_ID_AA64MMFR1_EL1. Boot CPU: 0xfabcdef000000001, CPU4: 0xfabcdef001000000' \
       2000003 'SANITY CHECK: Unexpected variation in SYS_ID_AA64MMFR1_EL1. Boot CPU: 0x0, CPU2: 0x1000000' \
       2000004 'SANITY CHECK: Unexpected variation in SYS_ID_AA64MMFR1_EL1. Boot CPU: 0x0, CPU7: 0x2000000' \
       2000005 'SANITY CHECK: Unexpected variation in SYS_ID_AA64MMFR1_EL1. PRIVATE' \
       2000006 'psi: inconsistent task state! task=999:kworker/PRIVATE cpu=3 psi_flags=0 clear=1 set=4' \
       2000007 'psi: inconsistent task state! task=999:PRIVATE cpu=1 psi_flags=0 clear=1 set=40' \
       2000008 'psi: task underflow! cpu=1 t=2 tasks=[0 0 0 0] clear=1 set=4' \
       2000009 'PRIVATE: touch matrix packet rejected: -84' \
       2000010 'PRIVATE: touch matrix packet rejected: -110' \
       2000011 'PRIVATE: THP gesture entry failed: -11; power retention refused' \
       2000012 'PRIVATE: USB PHY release unconfirmed: -61'
} | classify kernel 16 > "$tmp/kernel"
for key in mmfr1_other_value mmfr1_other_field mmfr1_opaque specsei_outside_cluster \
    psi_worker psi_group psi_iowait_clear_absent touch_eilseq touch_other gesture_eagain \
    gesture_retention_refused usb_phy_unconfirmed; do
    field "$tmp/kernel" "log.kernel.$key.count" 1
done
field "$tmp/kernel" log.kernel.specsei_only.count 5
field "$tmp/kernel" log.kernel.specsei_unique_cpus 5
field "$tmp/kernel" log.kernel.psi_task.count 2
field "$tmp/kernel" log.kernel.cap_hit 1
absent "$tmp/kernel" PRIVATE
absent "$tmp/kernel" fabcdef0

journal_fixture desktop 10 > "$tmp/desktop" <<'EOF'
{"__MONOTONIC_TIMESTAMP":"3001234","MESSAGE":"Detected a touch move that never has been down PRIVATE"}
{"__MONOTONIC_TIMESTAMP":"3999999","MESSAGE":"Detected a touch that never started"}
{"__MONOTONIC_TIMESTAMP":"3000000","MESSAGE":"LockScreenUi.qml PRIVATE onPamTimeoutChanged"}
{"__MONOTONIC_TIMESTAMP":"4000000","MESSAGE":"Detected a touch that never started"}
{"__MONOTONIC_TIMESTAMP":"4000003","MESSAGE":"invalid framebuffer status"}
{"__MONOTONIC_TIMESTAMP":"4000005","MESSAGE":"Failed to create an offscreen framebuffer"}
{"__MONOTONIC_TIMESTAMP":"4000011","MESSAGE":"libinput: PRIVATE event processing lagging behind by 88ms"}
{"__MONOTONIC_TIMESTAMP":"5000000","MESSAGE":[123,45]}
{"__MONOTONIC_TIMESTAMP":"6000000","MESSAGE":"PRIVATE\n7000000\tinvalid framebuffer status"}
EOF
field "$tmp/desktop" log.desktop.records 9
field "$tmp/desktop" log.desktop.fb_coincident_seconds 1
field "$tmp/desktop" log.desktop.unknown_in_pam_seconds 2
field "$tmp/desktop" log.desktop.lag_max_ms 88
field "$tmp/desktop" log.desktop.opaque 1
field "$tmp/desktop" log.desktop.unknown_end.peak_per_second 1
absent "$tmp/desktop" PRIVATE
journal_fixture crash 4 > "$tmp/crash" <<'EOF'
{"__MONOTONIC_TIMESTAMP":"101","COREDUMP_COMM":"kwin_wayland","COREDUMP_UNIT":"uke-tab-kb-938477.service","COREDUMP_SIGNAL":"25"}
{"__MONOTONIC_TIMESTAMP":"102","COREDUMP_COMM":"kwin_wayland","COREDUMP_UNIT":"PRIVATE","COREDUMP_USER_UNIT":"plasma-kwin_wayland.service","COREDUMP_SIGNAL":"11"}
EOF
field "$tmp/crash" log.crash.kwin_keyboard_test_sigxfsz.count 1
field "$tmp/crash" log.crash.kwin_session.count 1
absent "$tmp/crash" kwin_session_sigxfsz
absent "$tmp/crash" 938477
journal_fixture service 10 > "$tmp/service" <<'EOF'
{"__MONOTONIC_TIMESTAMP":"2","MESSAGE":"configured timeout 5s","UNIT":"PRIVATE"}
{"__MONOTONIC_TIMESTAMP":"3","MESSAGE":"timed out","_SYSTEMD_UNIT":"upower.service"}
{"__MONOTONIC_TIMESTAMP":"4","MESSAGE":"failed with result 'exit-code'","UNIT":"uke-userdata-accept.service","_SYSTEMD_UNIT":"init.scope"}
{"__MONOTONIC_TIMESTAMP":"5","MESSAGE":"scheduled restart job","UNIT":"PRIVATE.service"}
EOF
field "$tmp/service" log.service.timeout.count 1
field "$tmp/service" log.service.upower_timeout.count 1
field "$tmp/service" log.service.uke-userdata-accept_failure.count 1
absent "$tmp/service" PRIVATE
printf '%s\t%s\n' 11 'The system will suspend now!' 12 "Performing sleep operation 'suspend'..." \
    13 'System returned from sleep' 14 "Operation 'suspend' finished" |
    classify sleep 20 > "$tmp/sleep"
for k in intent entry returned completed; do field "$tmp/sleep" "log.sleep.$k.count" 1; done
printf '%s\n' 'packets=42 io_errors=1 active=938477 raw=PRIVATE x=1234 checksum_retries=2' |
    touch_fields > "$tmp/touch"
field "$tmp/touch" touch.packets 42
field "$tmp/touch" touch.io_errors 1
[[ $(wc -l < "$tmp/touch") == 3 ]] || fail touch
printf 'Id=uke-userdata-accept.service\nCPUUsageNSec=1234000\nMainPID=938477\nSubState=PRIVATE\n\nId=PRIVATE.service\nNRestarts=2\n' |
    unit_fields > "$tmp/unit"
field "$tmp/unit" unit.uke-userdata-accept.CPUUsageNSec 1234000
[[ $(wc -l < "$tmp/unit") == 1 ]] || fail unit
printf 'anon 12\nfile 34\nshmem 15\nunrecognized 22\n' | memory_stat upower > "$tmp/mem"
field "$tmp/mem" unit.upower.shmem_bytes 15
field "$tmp/mem" unit.upower.file_bytes 34
number enforcing <(printf '1') > "$tmp/selinux"
field "$tmp/selinux" enforcing 1

# Fixed synthetic inventories and monotonic counters. Only the input token,
# never a report, sees the simulated identifier below.
fixture() {
    local release=$1 t=$2 busy=$3 i pkg
    emit schema 2
    emit kernel "7.4.0-$release-senemos-development"
    emit guard verified
    emit mode meter
    emit clk_tck 100
    emit page_size 4096
    emit battery.before.begin_cs "$((t-3))"
    emit battery.before.end_cs "$((t-1))"
    emit battery.before.percent 55
    emit battery.before.temp_deci_c 243
    {
        for i in 0 1 2 3; do
            emit index "$i"
            emit begin_cs "$((t+2010*i))"
            emit profile low-power
            emit panel Off
            emit battery.status Discharging
            emit usb.role none
            emit usb.udc not_attached
            emit usb.wakeup enabled
            emit usb.control auto
            emit usb.partners 0
            emit usb.online 0
            emit usb.suspended_ms "$((20100*i))"
            emit usb.active_ms 99
            emit wlan.links 1
            for radio in wlan bluetooth; do
                emit "radio.$radio.readable" 1
                emit "radio.$radio.soft" 0
                emit "radio.$radio.hard" 0
            done
            emit radio.nfc.readable 0
            emit cpu.policy0.max_khz 1478400
            emit cpu.policy3.max_khz 2073600
            emit cpu.policy7.max_khz 2150400
            emit gpu.max_hz 633000000
            emit proc.kwin.instances 1
            emit proc.locker.instances 1
            emit proc.shell.instances 1
            emit proc.keyboard.instances 1
            emit proc.moisture.instances 1
            emit proc.moisture.generation ':938477-123456'
            emit proc.moisture.own_ticks "$((7*i))"
            emit proc.moisture.waited_ticks "$((20*i))"
            emit cgroup.uke-control-moisture-notify.instances 1
            emit cgroup.uke-control-moisture-notify.generation ':938477'
            emit cgroup.uke-control-moisture-notify.cpu_us "$((i*270321))"
            emit proc.unreadable 0
            emit resources.unreadable 0
            emit suspend.success 1
            emit suspend.fail 0
            emit cpu.busy_ticks "$((busy*i))"
            emit cpu.total_ticks "$((1000*i))"
            emit ufs.sda.written_sectors "$((i*10))"
            emit pressure.cpu.some_us "$((i*12345))"
            emit end_cs "$((t+2010*i+7))"
        done
    } | sample_fields
    emit battery.after.begin_cs "$((t+6038))"
    emit battery.after.end_cs "$((t+6039))"
    emit battery.after.temp_deci_c 244
    emit battery.after.percent 55
    emit suspend.mode s2idle
    emit system.selinux_enforcing 1
    emit system.failed_units 0
    emit system.pstore_entries 0
    emit thermal.zones 55
    emit thermal.enabled 55
    emit system.query ok
    emit units.query ok
    emit unit.uke-userdata-accept.ActiveEnterTimestampMonotonic 43546007
    emit unit.uke-userdata-accept.InactiveExitTimestampMonotonic 10170778
    emit rpm.query ok
    for pkg in uke-control uke-control-gui-qt uke-plasma-keyboard-rs uke-core-meta uke-recoveryctl \
               upower kwin plasma-workspace powerdevil wireplumber pipewire; do
        emit "rpm.$pkg" 1.2.3-1.fc46
    done
    emit log.kernel.query ok
    cat "$tmp/kernel" "$tmp/desktop" "$tmp/crash" "$tmp/service"
    emit finished_cs "$((t+6100))"
    emit complete 1
}

fixture 1 10000 9 > "$tmp/a"
fixture 1 20000 3 > "$tmp/b"
fixture 1 30000 7 > "$tmp/c"
fixture 2 10000 5 > "$tmp/d"
fixture 2 20000 1 > "$tmp/e"
fixture 2 30000 9 > "$tmp/f"
absent "$tmp/a" 938477
bash report.sh "$tmp/a" > "$tmp/summary"
jq -e '
   .clock.elapsed=={min_s:60.22,midpoint_s:60.3,max_s:60.38,start_to_start_s:60.3} and
   (.clock.intervals|length)==3 and
   .readings.cpu_busy_pct==0.9 and .readings.disk.sda.written_bytes==15360 and
   .readings.process.moisture.own_s==0.21 and .readings.process.moisture.waited_s==0.6 and
   .readings.cgroup["uke-control-moisture-notify"].cpu_us==810963 and
   .readings.pm.usb.suspended_fraction==1 and
   .readings.delta["pressure.cpu.some_us"]==37035 and
   .units["uke-userdata-accept"].activation_us==33375229 and
   .logs.kernel.coverage=="partial" and .logs.desktop.coverage=="partial" and
   .logs.sleep.coverage=="unavailable" and .logs.crash.coverage=="retained_records" and
   .logs.service.counts.upower_timeout.count==1' "$tmp/summary" >/dev/null || fail summary

sed -e 's/^schema\t2$/schema\t1/' -e 's/^guard\tverified$/boot\tabcdef0123456789/' \
    -e '/cgroup.*generation/d' "$tmp/a" > "$tmp/old"
bash report.sh "$tmp/old" > "$tmp/legacy"
absent "$tmp/legacy" abcdef0123456789
jq -e '.readings.cgroup["uke-control-moisture-notify"] |
        .cpu_us==null and .unverified_cpu_us==810963' "$tmp/legacy" >/dev/null || fail legacy
sed -e 's/^mode\tmeter$/mode\tsnapshot/' -e '/^sample\.[123]\./d' "$tmp/a" > "$tmp/snap"
bash report.sh "$tmp/snap" | jq -e '.clock.elapsed==null and .readings.cpu_busy_pct==null and
  .readings.process.moisture.own_s==null' >/dev/null || fail snapshot

sed -e 's/^sample\.2\.proc\.moisture\.generation\t1$/sample.2.proc.moisture.generation\t2/' \
    -e 's/^sample\.2\.cgroup\.\(.*\)\.generation\t1$/sample.2.cgroup.\1.generation\t2/' \
    -e 's/^sample\.2\.cpu\.busy_ticks.*/sample.2.cpu.busy_ticks\t1/' "$tmp/a" > "$tmp/reset"
bash report.sh "$tmp/reset" | jq -e '.readings |
    .cpu_busy_pct==null and .process.moisture.own_s==null and
    .cgroup["uke-control-moisture-notify"].cpu_us==null' >/dev/null || fail reset

for expr in '/^complete/d' '/^mode/p' '/^sample\.1\./d' 's/profile\tlow-power/profile\tPRIVATE/' \
    's/^guard.*/boot\tabcdef0123456789/' 's/^sample.2.end_cs.*/sample.2.end_cs\t3/' \
    's/^clk_tck.*/clk_tck\t0/' 's/^schema.*/schema\t3/'; do
    sed "$expr" "$tmp/a" > "$tmp/bad"
    rejects "$tmp/bad"
done
head -c 262145 /dev/zero > "$tmp/bad"
rejects "$tmp/bad"

pair=("$tmp"/{a,b,c} -- "$tmp"/{d,e,f})
bash report.sh "${pair[@]}" > "$tmp/pairs"
jq -e '.changed=="kernel" and .pairs==3 and
       .metrics.cpu_busy_pct.before.median==0.7 and .metrics.cpu_busy_pct.after.max==0.9 and
       .metrics.cpu_busy_pct.paired_change.median < -0.19 and
       .metrics.cpu_busy_pct.paired_change.median > -0.21 and
       .metrics.ufs_irq_per_s==null' "$tmp/pairs" >/dev/null || fail comparison
rejects "$tmp/a" "$tmp/b" -- "$tmp/d" "$tmp/e"
rejects "$tmp/a" "$tmp/a" "$tmp/c" -- "$tmp/d" "$tmp/e" "$tmp/f"
rejects "$tmp"/{a,b,c} -- "$tmp"/{a,b,c}
for expr in 's/panel\tOff/panel\tOn/' 's/^sample.3.suspend.success.*/sample.3.suspend.success\t2/' \
    's/^sample.3.usb.suspended_ms.*/sample.3.usb.suspended_ms\t73000/' \
    's/^battery.after.begin_cs.*/battery.after.begin_cs\t1/' \
    's/^\(rpm\.kwin\).*/\1\t2.3.4-1.fc46/' 's/selinux_enforcing\t1/selinux_enforcing\t0/'; do
    sed "$expr" "$tmp/f" > "$tmp/bad"
    rejects "$tmp"/{a,b,c} -- "$tmp"/{d,e} "$tmp/bad"
done
echo 'Device health: guards, privacy, classifiers, units, continuity and paired trials passed'
