#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Stream to a guarded root bash on Uke with arguments RELEASE BOOT [snapshot|meter].
# BOOT is the first 16 digits of sha256sum /proc/sys/kernel/random/boot_id,
# including the newline. Save the TSV receipt on the host. A receipt without
# a final complete field is invalid. The meter takes three 20 second waits.
# Run through an outer timeout (e.g. 150s) with a 256 KiB output cap.
# No tracing, sysfs writes, service changes or persistent collector.

emit() {
    printf '%s\t%s\n' "$1" "$2"
}

abort() {
    emit abort "$1"
    exit 2
}

guard() {
    local target=$1 boot=$2 digest dt
    [[ $EUID == 0 && $(uname -m) == aarch64 ]] || abort platform
    for dt in xiaomi,uke qcom,sm7675; do
        grep -zFxq "$dt" /proc/device-tree/compatible || abort board
    done
    [[ $(uname -r) == "$target" ]] || abort kernel
    digest=$(sha256sum /proc/sys/kernel/random/boot_id) || abort boot
    [[ ${digest:0:16} == "$boot" ]] || abort boot
    [[ ! -e /run/systemd/shutdown/scheduled ]] || abort shutdown
    if pgrep -x 'dnf|dnf5|rpm|rpmdb|dracut|kernel-install|fastboot|systemd-reboot' >/dev/null; then
        abort busy
    else
        [[ $? == 1 ]] || abort pgrep
    fi
    [[ $(</sys/class/power_supply/qcom-battmgr-bat/health) == Good ]] || abort battery
}

# A journal record can contain identifiers, coordinates or text. Emit only
# fixed classifications, counts and boot-relative times. Cap the most recent
# records of each class and treat unreadable or binary messages as opaque.
classify() {
    gawk -v group="$1" -v limit="$2" '
    BEGIN { FS = OFS = "\t"; scope = "log." group "." }
    function out(k,v) { print scope k,v }
    function stamp(k,v) { out(k,sprintf("%.0f",v)) }
    function mark(k,     bucket) {
        if (!(k in n) || t < first[k]) first[k] = t
        if (!(k in n) || t > last[k]) last[k] = t
        ++n[k]
        bucket = int(t / 1000000)
        if (++bin[k,bucket] > peak[k]) peak[k] = bin[k,bucket]
        seconds[bucket] = 1
    }
    function specsei(m,     bits,a,b,idx,pos) {
        # ID_AA64MMFR1_EL1.SpecSEI occupies bits 27..24. Compare padded
        # strings to avoid rounded 64-bit values in normal awk arithmetic.
        if (!match(m,/boot cpu: 0x([0-9a-f]{1,16}), cpu([0-9]+): 0x([0-9a-f]{1,16})$/,bits))
            return mark("mmfr1_opaque")
        a = sprintf("%16s",bits[1]); b = sprintf("%16s",bits[3])
        gsub(/ /,"0",a); gsub(/ /,"0",b)
        idx = bits[2] + 0
        if (("x" substr(a,1,9) substr(a,11)) != ("x" substr(b,1,9) substr(b,11)))
            return mark("mmfr1_other_field")
        pos = substr(a,10,1) substr(b,10,1)
        if (!(pos == "01" || pos == "10")) return mark("mmfr1_other_value")
        if (idx < 3 || idx > 7) return mark("specsei_outside_cluster")
        mark("specsei_cpu" idx); cpus[idx] = 1
        mark("specsei_only")
    }
    function kern(m) {
        if (m ~ /psi: inconsistent task state!/) {
            mark("psi_task")
            if (m ~ / psi_flags=0 clear=1 set=4$/) {
                mark("psi_iowait_clear_absent")
                if (m ~ / task=[0-9]+:kworker\//) mark("psi_worker")
            }
        } else if (m ~ /psi: task underflow!/) mark("psi_group")
        else if (m ~ /sanity check: unexpected variation in sys_id_aa64mmfr1_el1\./) specsei(m)
        else if (m ~ /sanity check: unexpected variation/) mark("cpu_other_variation")
        else if (m ~ /touch matrix packet rejected:/) {
            mark("touch_rejected"); mark(m ~ /: -84$/ ? "touch_eilseq" : "touch_other")
        } else if (m ~ /thp gesture entry failed:/) {
            mark("gesture_failed")
            if (m ~ /: -11;/) mark("gesture_eagain")
            if (m ~ /power retention refused/) mark("gesture_retention_refused")
        } else if (m ~ /o82 front color reading unavailable:/)
            mark(m ~ /: -61$/ ? "color_enodata" : "color_other")
        else if (m ~ /was not queued to ep0out/) mark("ep0out_cancel")
        else if (m ~ /ath11k/ && m ~ /failed to set the requested country/) mark("regulatory_country")
        else if (m ~ /ath11k/ && m ~ /failed to process regulatory info -22/) mark("regulatory_invalid")
        else if (m ~ /ath11k/ && m ~ /failed to flush transmit queue/) mark("wlan_tx_flush")
        else if (m ~ /its@.*devices table too large, reduce ids/) mark("its_ids")
        else if (m ~ /its@.*devices too large, reduce its pages/) mark("its_pages")
        else if (m ~ /(iommu|smmu).*(fault|fail|error)/) mark("iommu_fault")
        else if (m ~ /ufshcd|ufs-qcom|ufs_qcom/) mark("ufs_warning")
        else if (m ~ /^(bug:|warning: cpu:|kernel panic|oops:)|watchdog: .*lockup/) mark("kernel_fault")
        else if (m ~ /invoked oom-killer|out of memory: killed process/) mark("oom_message")
        else if (m ~ /gpt:|gpt .*corrupt/) mark("gpt_message")
        else if (m ~ /usb phy release unconfirmed/) mark("usb_phy_unconfirmed")
        else if (m ~ /usb wake (release|setup) failed/) mark("usb_wake_failed")
        else if (m ~ /dwc3/) mark("usb_warning")
        else if (m ~ /remoteproc.*(crash|fault|fatal)/) mark("rproc_fault")
        else if (m ~ /supply .* not found, using dummy/) mark("dummy_supply")
        else if (m ~ /regulator/) mark("regulator_message")
        else if (m ~ /firmware/) mark("firmware_message")
        else if (m ~ /taint/) mark("taint_message")
        else if (m ~ /efi:|uefi/) mark("efi_message")
        else mark("other")
    }
    function desk(m,    lag) {
        if (index(m,"detected a touch move that never has been down")) mark("unknown_move")
        else if (index(m,"detected a touch that never started")) mark("unknown_end")
        else if (index(m,"invalid framebuffer status")) mark("invalid_fb")
        else if (index(m,"failed to create an offscreen framebuffer")) mark("failed_fb")
        else if (m ~ /lockscreenui\.qml.*onpamtimeoutchanged/) mark("pam_binding")
        else if (m ~ /dockslide\.qml.*unable to assign \[undefined\] to double/) mark("dock_binding")
        else if (m ~ /inputhandle.*binding loop detected.*visible/) mark("handle_binding")
        else if (m ~ /libinput:.*event processing lagging behind/) {
            mark("libinput_lag")
            if (match(m,/lagging behind by ([0-9]{1,8})ms/,lag)) {
                if (lag[1]+0 > max_lag) max_lag = lag[1]+0
                ++lag_count
            }
        } else if (m ~ /egl|pageflip|drm|framebuffer/) mark("graphics_other")
        else mark("other")
    }
    function sleep_log(m) {
        if (m ~ /the system will suspend|suspending system/) mark("intent")
        else if (m ~ /performing sleep operation .suspend/) mark("entry")
        else if (m ~ /system returned from sleep/) mark("returned")
        else if (m ~ /operation .suspend. finished/) mark("completed")
        else if (m ~ /failed to .*suspend|failed to .*sleep|suspend .*failed/) mark("failed")
        else if (m ~ /inhibit.*(sleep|suspend)|(sleep|suspend).*inhibit/) mark("inhibitor_message")
        else mark("other")
    }
    function service(m,unit,     reason) {
        if (m ~ /scheduled restart job/) reason="restart"
        else if (m ~ /timed out|timeout expired|failed with result .timeout./) reason="timeout"
        else if (m ~ /out of memory|oom-kill/) reason="oom"
        else if (m ~ /failed with result|failed to start|main process exited|control process exited/) reason="failure"
        else { mark("other"); return }
        mark(reason)
        if (unit ~ /^(uke-(userdata-accept|charge-protection|kernel-retention|ssc-root|ssc-sensors|adsp-audio|recovery-sync|control-flashlight)|upower|NetworkManager)\.service$/) {
            sub(/\.service$/, "", unit)
            mark(unit "_" reason)
        }
    }
    function crash(m,    c) {
        if (m ~ /^kwin_wayland /) {
            c = m ~ / plasma-kwin_wayland\.service$/ ? "kwin_session" : "kwin_other"
            if (m ~ / uke-tab-kb-[0-9]+\.service$/) c = "kwin_keyboard_test"
            mark(c)
            if (m ~ /^kwin_wayland 25 /) mark(c "_sigxfsz")
        } else if (m ~ /^plasmashell /) mark("plasmashell")
        else if (m ~ /^uke-/) mark("uke")
        else mark("other")
    }
    {
        if ($1 !~ /^[0-9]{1,15}$/ || NF != (group == "service" ? 3 : 2)) { ++opaque; next }
        t = $1 + 0
        if (!seen || t < oldest) oldest = t
        if (!seen || t > newest) newest = t
        ++seen
        if ($2 == "-") { ++opaque; next }
        m = tolower($2)
        if (group == "kernel") kern(m)
        else if (group == "desktop") desk(m)
        else if (group == "sleep") sleep_log(m)
        else if (group == "service") service(m,$3)
        else if (group == "crash") crash(m)
    }
    END {
        out("records",NR)
        out("cap_hit",NR >= limit ? 1 : 0)
        out("opaque",opaque+0)
        if (seen) { stamp("oldest_us",oldest); stamp("newest_us",newest) }
        for (k in n) {
            out(k ".count",n[k])
            stamp(k ".first_us",first[k]); stamp(k ".last_us",last[k])
            out(k ".peak_per_second",peak[k])
        }
        if (group == "kernel") out("specsei_unique_cpus",length(cpus))
        if (group == "desktop") {
            for (s in seconds) {
                # Co-occurrence only. These are neither distinct touches nor
                # failed frames and the two diagnostics need not be paired.
                if (bin["invalid_fb",s] && bin["failed_fb",s]) ++fb_seconds
                if (bin["pam_binding",s])
                    overlaps += bin["unknown_move",s] + bin["unknown_end",s]
            }
            out("fb_coincident_seconds",fb_seconds+0)
            out("unknown_in_pam_seconds",overlaps+0)
            if (lag_count) out("lag_max_ms",max_lag)
        }
    }'
}

journal() {
    local key=$1 limit=$2 fields=MESSAGE
    shift 2
    if [[ $key == crash ]]; then fields=COREDUMP_COMM,COREDUMP_SIGNAL,COREDUMP_USER_UNIT,COREDUMP_UNIT; fi
    if [[ $key == service ]]; then fields=MESSAGE,_SYSTEMD_UNIT,UNIT; fi
    if timeout -k 1s 6s journalctl -b --no-pager --quiet -o json --output-fields="$fields" -n "$limit" "$@" |
        jq -r --arg key "$key" '
           def scalar: if type == "string" then . else "-" end;
           [(.__MONOTONIC_TIMESTAMP|scalar),
                (if $key == "crash" then
                    [(.COREDUMP_COMM|scalar),(.COREDUMP_SIGNAL|scalar),
                     ((.COREDUMP_USER_UNIT // .COREDUMP_UNIT)|scalar)]|join(" ")
                 elif $key == "service" then (.MESSAGE|scalar), ((.UNIT // ._SYSTEMD_UNIT)|scalar)
                 else .MESSAGE|scalar end)] | @tsv' |
        classify "$key" "$limit"; then
        emit "log.$key.query" ok
    else
        emit "log.$key.query" failed
    fi
}

number() {
    local v=
    # selinuxfs attributes may omit the newline.
    if [[ -r $2 ]] && { IFS= read -r v < "$2" || [[ -n $v ]]; } && [[ $v =~ ^[0-9]{1,18}$ ]]; then
        emit "$1" "$v"
    fi
    return 0
}

choice() {
    local v option
    if [[ -r $2 ]] && IFS= read -r v < "$2"; then
        for option in "${@:3}"; do
            if [[ $option == "$v" ]]; then
                emit "$1" "${option// /_}"
                return 0
            fi
        done
        emit "$1" other
    fi
    return 0
}

uptime_stamp() {
    local value
    read -r value _ < /proc/uptime || return 1
    [[ $value =~ ^[0-9]+\.[0-9][0-9]$ ]] || return 1
    emit "$1" "${value/./}"
}

pm_domain() {
    local key=$1 p=/sys/bus/platform/devices/$2/power
    choice "$key.control" "$p/control" on auto
    choice "$key.state" "$p/runtime_status" active suspended suspending resuming unsupported error
    number "$key.active_ms" "$p/runtime_active_time"
    number "$key.suspended_ms" "$p/runtime_suspended_time"
}

# Power-supply reads can issue firmware requests. Keep the additional
# temperature and capacity observations outside the CPU measurement.
battery_sample() {
    local bat=/sys/class/power_supply/qcom-battmgr-bat temp
    uptime_stamp "battery.$1.begin_cs"
    number "battery.$1.percent" "$bat/capacity"
    if read -r temp < "$bat/temp" && [[ $temp =~ ^-?[0-9]{1,5}$ ]]; then
        emit "battery.$1.temp_deci_c" "$temp"
    fi
    uptime_stamp "battery.$1.end_cs"
}

radios() {
    local type d hard soft h s n
    for type in bluetooth wlan nfc; do
        n=0 h=0 s=0
        for d in /sys/class/rfkill/*; do
            [[ $(<"$d/type") == "$type" ]] || continue
            read -r hard < "$d/hard" || continue
            read -r soft < "$d/soft" || continue
            [[ $hard =~ ^[01]$ && $soft =~ ^[01]$ ]] || continue
            n=$((n+1)) h=$((h+hard)) s=$((s+soft))
        done
        emit "radio.$type.readable" "$n"
        if (( n > 0 )); then
            emit "radio.$type.hard" "$h"
            emit "radio.$type.soft" "$s"
        fi
    done
}

# The process population token is internal to the collector. Only generation
# changes leave the tablet. Waited-for child CPU is separate from own CPU.
processes() {
    gawk '
    BEGIN {
        OFS = "\t"
        split("kwin_wayland kscreenlocker_g plasmashell uke-plasma-keyb uke-kernel-upda uke-charge-cont uke-control display-dock uke-speaker-ori wireplumber pipewire upowerd motion-screen iio-sensor-prox fastrpc-session", comm)
        split("kwin locker shell keyboard update protection control dock speaker wireplumber pipewire upower motion sensor fastrpc", keys)
        for (i in comm) roles["(" comm[i] ")"] = keys[i]
        keys[length(keys)+1]="moisture"
    }
    BEGINFILE { if (ERRNO != "") { ++lost; nextfile } }
    FNR == 1 && $1 ~ /^[0-9]+$/ && $2 in roles && $14 ~ /^[0-9]+$/ &&
        $15 ~ /^[0-9]+$/ && $16 ~ /^[0-9]+$/ && $17 ~ /^[0-9]+$/ && $22 ~ /^[0-9]+$/ {
        k = roles[$2]
        if (k == "control") {
            path = FILENAME; sub(/\/stat$/, "/cgroup", path)
            if ((getline line < path) <= 0) ++lost
            else if (line ~ /\/uke-control-moisture-notify\.service$/) k="moisture"
            close(path)
        }
        ++n[k]
        token[k] = token[k] ":" $1 "-" $22
        own[k] += $14 + $15
        children[k] += $16 + $17
    }
    END {
        for (i in keys) {
            k = keys[i]
            print "proc." k ".instances",n[k]+0
            if (!n[k]) continue
            print "proc." k ".own_ticks",sprintf("%.0f",own[k])
            print "proc." k ".waited_ticks",sprintf("%.0f",children[k])
            print "proc." k ".generation",token[k]
        }
        print "proc.unreadable",lost+0
    }' /proc/[0-9]*/stat
}

cgroups() {
    local f v name n cpu p inode token
    for name in uke-charge-protection upower uke-control-moisture-notify plasma-kwin_wayland \
                plasma-plasmashell plasma-powerdevil uke-control-display-dock uke-motion-screen \
                uke-ssc-root uke-ssc-sensors uke-adsp-audio; do
        n=0 cpu=0 token=
        for f in "/sys/fs/cgroup/system.slice/$name.service/cpu.stat" \
                /sys/fs/cgroup/user.slice/*/user@*.service/{app.slice,background.slice,session.slice}/"$name.service/cpu.stat" \
                /sys/fs/cgroup/user.slice/*/user@*.service/"$name.service/cpu.stat"; do
            if [[ -r $f ]] && inode=$(stat -Lc %i -- "$f") &&
                read -r p v < "$f" && [[ $p == usage_usec && $v =~ ^[0-9]{1,17}$ ]]; then
                n=$(( n + 1 ))
                cpu=$(( cpu + 10#$v ))
                token+=":$inode"
            fi
        done
        if (( n > 0 )); then
            emit "cgroup.$name.instances" "$n"
            emit "cgroup.$name.cpu_us" "$cpu"
            emit "cgroup.$name.generation" "$token"
        fi
    done
}

# These are current cgroup bytes, not a decomposition of MemoryPeak.
# File includes shmem. Never add the two to estimate memory used.
memory_stat() {
    gawk -v unit="$1" '$1 ~ /^(anon|file|shmem|kernel)$/ && $2 ~ /^[0-9]{1,18}$/ {
        print "unit." unit "." $1 "_bytes\t" $2
    }'
}

resources() {
    gawk '
    BEGIN { OFS = "\t" }
    function put(k,v) { print k,sprintf("%.0f",v) }
    BEGINFILE { if (ERRNO != "") { ++lost; nextfile } }
    FILENAME == "/proc/stat" && $1 == "cpu" {
        for (i=2; i<=9; i++) total += $i
        put("cpu.total_ticks",total)
        put("cpu.busy_ticks",total-$5-$6)
        put("cpu.iowait_ticks",$6)
    }
    FILENAME == "/proc/stat" && $1 ~ /^(ctxt|processes|intr)$/ { put("cpu." $1,$2) }
    FILENAME == "/proc/vmstat" && $1 ~ /^(pgmajfault|oom_kill|pswpin|pswpout|nr_written|allocstall_normal|thp_fault_alloc|thp_fault_fallback)$/ {
        put("vm." $1,$2)
    }
    FILENAME == "/proc/meminfo" && $1 ~ /^(MemAvailable|SwapFree|Dirty|Writeback|SUnreclaim|AnonHugePages|Shmem):$/ {
        sub(/:$/,"",$1); put("mem." $1 "_kib",$2)
    }
    FILENAME ~ /^\/proc\/pressure\/(cpu|memory|io|irq)$/ && $1 ~ /^(some|full)$/ && $NF ~ /^total=[0-9]+$/ {
        split(FILENAME,path,"/"); put("pressure." path[4] "." $1 "_us",substr($NF,7))
    }
    FILENAME == "/proc/diskstats" && $3 ~ /^sd[a-f]$/ {
        put("ufs." $3 ".read_sectors",$6); put("ufs." $3 ".written_sectors",$10)
        put("ufs." $3 ".io_ms",$13)
    }
    FILENAME == "/proc/net/dev" && $1 ~ /^(wlan|wlp)[A-Za-z0-9_.-]*:$/ {
        ++links; rx+=$2; tx+=$10; rxe+=$4; txe+=$12; rxd+=$5; txd+=$13
    }
    FILENAME == "/proc/interrupts" && FNR == 1 {
        ncpu=0; for (i=1; i<=NF; i++) if ($i ~ /^CPU[0-9]+$/) ++ncpu
    }
    FILENAME == "/proc/interrupts" && $1 ~ /^[0-9]+:$/ && ncpu {
        k = ""
        if ($NF == "ufshcd") k="ufs"
        else if ($NF == "arch_timer") k="timer"
        else if ($NF == "spi1.0") k="touch_spi"
        else if ($NF == "msm-kms") k="display"
        else if ($NF == "gpi-dma") k="gpi"
        else if ($NF ~ /^apps_rsc-drv-/) k="rsc"
        else if ($NF ~ /^(ce[0-9]+|DP_EXT_IRQ)$/) k="wlan_candidate"
        if (k != "") for (i=2; i<=1+ncpu; i++) irq[k] += $i
    }
    FILENAME ~ /\/cpuidle\/state[0-9]+\/time$/ && $1 ~ /^[0-9]+$/ {
        split(FILENAME,path,"/"); idle[path[8]] += $1
    }
    FILENAME == "/sys/kernel/debug/wakeup_sources" && $3 ~ /^[0-9]+$/ && $4 ~ /^[0-9]+$/ {
        k = ""
        if ($1 == "a600000.ssusb") k="usb"
        else if ($1 == "qcom-battmgr-bat") k="battery"
        else if ($1 == "spi1.0") k="touch_spi"
        else if ($1 ~ /:rtc@/) k="rtc"
        if (k != "") { events[k] += $3; wakes[k] += $4 }
    }
    END {
        for (k in irq) put("irq." k,irq[k])
        for (k in idle) put("idle." k "_us",idle[k])
        for (k in events) { put("ws." k ".events",events[k]); put("ws." k ".wakeups",wakes[k]) }
        put("wlan.links",links)
        if (links) {
            put("wlan.rx_bytes",rx); put("wlan.tx_bytes",tx)
            put("wlan.rx_errors",rxe); put("wlan.tx_errors",txe)
            put("wlan.rx_drop",rxd); put("wlan.tx_drop",txd)
        }
        put("resources.unreadable",lost)
    }' /proc/{stat,vmstat,meminfo,diskstats,interrupts,net/dev,pressure/cpu,pressure/io,pressure/memory,pressure/irq} \
       /sys/devices/system/cpu/cpu*/cpuidle/state*/time /sys/kernel/debug/wakeup_sources
}

# Read cached counters only. Exclude the active-contact mask and all coordinates.
touch_fields() {
    gawk '{ for (i=1; i<=NF; i++) {
        split($i,f,"=")
        if (f[1] ~ /^(packets|errors|calibrated|ready|io_errors|recoveries|fault|panel_ready|suspended|irq_enabled|checksum_retries|checksum_recovered|checksum_second_reads|page_reuses|page_blocked)$/ && f[2] ~ /^[0-9]{1,18}$/)
            print "touch." f[1] "\t" f[2]
    } }'
}

sample() {
    local profile=/sys/firmware/acpi/platform_profile cpu
    emit index "$1"
    uptime_stamp begin_cs
    local partners=(/sys/class/typec/port*-partner)
    if [[ ! -r $profile ]]; then
        local profiles=(/sys/class/platform-profile/*/profile)
        if (( ${#profiles[@]} == 1 )); then profile=${profiles[0]}; fi
    fi
    choice profile "$profile" low-power balanced performance quiet cool balanced-performance
    local dsi=(/sys/class/drm/card*-DSI-*/dpms)
    if (( ${#dsi[@]} == 1 )); then choice panel "${dsi[0]}" On Off Standby Suspend; fi
    choice usb.role /sys/class/usb_role/a600000.ssusb-role-switch/role none host device
    choice usb.wakeup /sys/bus/platform/devices/a600000.ssusb/power/wakeup enabled disabled
    if [[ -d /sys/class/typec ]]; then emit usb.partners "${#partners[@]}"; fi
    choice usb.udc /sys/class/udc/a600000.ssusb/state 'not attached' configured addressed suspended powered default
    number usb.online /sys/class/power_supply/qcom-battmgr-usb/online
    choice battery.status /sys/class/power_supply/qcom-battmgr-bat/status Discharging Charging 'Not charging' Full
    number suspend.success /sys/power/suspend_stats/success
    number suspend.fail /sys/power/suspend_stats/fail
    radios
    number touch.gesture_armed /sys/bus/spi/devices/spi1.0/gesture_wake_armed
    if [[ -r /sys/bus/spi/devices/spi1.0/input_stats ]]; then
        touch_fields < /sys/bus/spi/devices/spi1.0/input_stats
    fi
    for cpu in 0 3 7; do
        number "cpu.policy$cpu.max_khz" "/sys/devices/system/cpu/cpufreq/policy$cpu/scaling_max_freq"
        number "cpu.policy$cpu.hardware_max_khz" "/sys/devices/system/cpu/cpufreq/policy$cpu/cpuinfo_max_freq"
    done
    number gpu.max_hz /sys/class/devfreq/3d00000.qcom,kgsl-3d0/max_freq
    pm_domain usb a600000.ssusb
    pm_domain gpu 3d00000.qcom,kgsl-3d0
    pm_domain display ae01000.display-controller
    pm_domain dp af54000.displayport-controller
    pm_domain iris aa00000.video-codec
    pm_domain ufs 1d84000.ufshc
    resources
    cgroups
    processes
    uptime_stamp end_cs
}

sample_stream() {
    local s=0
    sample 0
    if [[ $1 == meter ]]; then
        for s in 1 2 3; do
            sleep 20
            sample "$s"
        done
    fi
}

sample_fields() {
    gawk '
    BEGIN { FS=OFS="\t"; s=-1 }
    $1 == "index" { s=$2; next }
    $1 ~ /\.generation$/ {
        if (!($1 in prev) || prev[$1] != $2 || last[$1]+1 != s) ++version[$1]
        prev[$1]=$2; last[$1]=s
        # This is a local ordinal. No process IDs or start times are emitted.
        print "sample." s "." $1,version[$1]
        next
    }
    { print "sample." s "." $1,$2 }
    '
}

unit_fields() {
    gawk '
    BEGIN { RS=""; FS="\n"; OFS="\t" }
    {
        delete data; key=""
        for (i=1; i<=NF; i++) {
            split($i,fields,"=")
            if (fields[1] == "Id" && fields[2] ~ /^((uke-(userdata-accept|charge-protection|kernel-retention|ssc-root|ssc-sensors|adsp-audio|recovery-sync|control-flashlight)|upower|NetworkManager)\.service|graphical\.target)$/) {
                key=fields[2]; sub(/\.(service|target)$/,"",key)
            }
            if (fields[1] ~ /^(CPUUsageNSec|MemoryCurrent|MemoryPeak|NRestarts|ActiveEnterTimestampMonotonic|InactiveExitTimestampMonotonic|ExecMainStartTimestampMonotonic|ExecMainExitTimestampMonotonic)$/ && fields[2] ~ /^[0-9]{1,18}$/)
                data[fields[1]]=fields[2]
            if (fields[1] ~ /^(LoadState|ActiveState|SubState|Result)$/ && fields[2] ~ /^(loaded|not-found|active|inactive|running|exited|dead|failed|success|timeout|exit-code|signal|core-dump|start-limit-hit|oom-kill|condition|activating|deactivating|auto-restart)$/)
                data[fields[1]]=fields[2]
        }
        if (key != "") for (k in data) print "unit." key "." k,data[k]
    }'
}

memory() {
    # Match known commands only. A different inode after a package upgrade
    # calls for a separate digest check. It need not mean different bytes.
    local f p comm key path line other=0 scanned=0
    for f in /proc/[0-9]*/exe; do
        p=${f%/*}
        IFS= read -r comm < "$p/comm" || continue
        case $comm in
            kwin_wayland) key=kwin ;;
            kscreenlocker_g) key=locker ;;
            plasmashell) key=shell ;;
            uke-plasma-keyb) key=keyboard ;;
            uke-kernel-upda) key=update ;;
            uke-charge-cont) key=protection ;;
            uke-control)
                IFS= read -r line < "$p/cgroup" || continue
                case $line in
                    */uke-control-moisture-notify.service) key=moisture ;;
                    *) key=control ;;
                esac ;;
            motion-screen) key=motion ;;
            display-dock) key=dock ;;
            uke-speaker-ori) key=speaker ;;
            upowerd) key=upower ;;
            wireplumber) key=wireplumber ;;
            pipewire) key=pipewire ;;
            iio-sensor-prox) key=sensor ;;
            fastrpc-session)
                IFS= read -r line < "$p/cgroup" || continue
                case $line in
                    */uke-ssc-root.service) key=ssc_root ;;
                    */uke-ssc-sensors.service) key=ssc_sensors ;;
                    */uke-adsp-audio.service) key=adsp_audio ;;
                    *) continue ;;
                esac ;;
            *) continue ;;
        esac
        if ((scanned >= 48)); then other=1; break; fi
        scanned=$((scanned+1))
        path=$(readlink "$f") || continue
        path=${path% (deleted)}
        case $path in
            /usr/bin/*|/usr/libexec/*|/usr/lib64/libexec/*) ;;
            *) continue ;;
        esac
        if [[ ! -f $path ]]; then
            emit "$key.no_stored_file" 1
        elif [[ $f -ef $path ]]; then
            emit "$key.same_inode" 1
        else
            emit "$key.changed_inode" 1
        fi
        if ! gawk -v key="$key" '$1 ~ /^(Pss|Pss_Anon|Pss_Shmem|SwapPss):$/ && $2 ~ /^[0-9]+$/ {
                sub(/:$/,"",$1); print key "." $1 "_kib\t" $2
            }' "$p/smaps_rollup"; then emit "$key.unreadable" 1; fi
    done
    emit cap_hit "$other"
}

presence() {
    local d policy name count=0 active=0 seen=0
    local stores=(/sys/fs/pstore/*)
    if [[ -r /sys/fs/pstore ]]; then emit system.pstore_entries "${#stores[@]}"; fi
    number system.taint /proc/sys/kernel/tainted
    number system.selinux_enforcing /sys/fs/selinux/enforce
    for d in /sys/class/thermal/thermal_zone*; do
        count=$((count+1))
        if [[ -r $d/mode ]] && read -r policy < "$d/mode"; then
            seen=$((seen+1))
            if [[ $policy == enabled ]]; then active=$((active+1)); fi
        fi
    done
    emit thermal.zones "$count"
    emit thermal.readable "$seen"
    emit thermal.enabled "$active"
    for d in /sys/class/remoteproc/*; do
        read -r name < "$d/name" || continue
        case $name in
            adsp|cdsp|wpss) choice "firmware.$name" "$d/state" offline suspended running crashed detached attached ;;
        esac
    done
    if read -r policy < /sys/power/mem_sleep && [[ $policy =~ \[(s2idle|shallow|deep)\] ]]; then
        emit suspend.mode "${BASH_REMATCH[1]}"
    fi
    local compat=/sys/bus/platform/devices/a600000.ssusb/of_node/compatible
    if [[ -r $compat ]]; then
        if grep -zFxq qcom,sm7675-dwc3-typec "$compat"; then emit usb.typec_dt 1; else emit usb.typec_dt 0; fi
    fi
    local ucsi=(/sys/bus/auxiliary/devices/pmic_glink.ucsi.*/driver)
    if [[ -d /sys/bus/auxiliary/devices ]]; then emit usb.ucsi_bound "${#ucsi[@]}"; fi
    count=0 active=0 seen=0
    for d in /sys/bus/iio/devices/iio:device*; do
        read -r name < "$d/name" || continue
        [[ $name == uke-ssc-* ]] || continue
        count=$((count+1))
        [[ -r $d/buffer/enable ]] || continue
        read -r policy < "$d/buffer/enable" || continue
        [[ $policy == 0 || $policy == 1 ]] || continue
        seen=$((seen+1))
        active=$((active+policy))
        case $name in
            uke-ssc-accel|uke-ssc-front-light|uke-ssc-rear-light|uke-ssc-dual-light|uke-ssc-proximity|uke-ssc-gravity|uke-ssc-rotv)
                emit "iio.${name#uke-ssc-}.enabled" "$policy" ;;
        esac
    done
    emit iio.ssc "$count"
    emit iio.readable "$seen"
    emit iio.enabled "$active"
    for d in /sys/block/sd[a-f]; do
        number "storage.${d##*/}.read_ahead_kib" "$d/queue/read_ahead_kb"
        number "storage.${d##*/}.nr_requests" "$d/queue/nr_requests"
    done
    choice vm.zswap /sys/module/zswap/parameters/enabled Y N
    number vm.swappiness /proc/sys/vm/swappiness
    local ramdisks=(/sys/block/zram[0-9]*)
    emit vm.zram_devices "${#ramdisks[@]}"
    [[ ! -e /dev/tee0 ]] || emit storage.tee_node 1
    [[ ! -e /dev/uke-hwkm-luks ]] || emit storage.hwkm_node 1
    if [[ -r /proc/asound/cards ]]; then
        gawk '/^[[:space:]]*[0-9]+[[:space:]]+\[/ { ++cards; if ($0 ~ /uke7_3_9-65u/) ++alias }
            END{ print "sound.cards\t" cards+0; print "sound.ucm_alias\t" alias+0 }' /proc/asound/cards
    fi
    local pcm=(/proc/asound/card*/pcm*/sub*/status)
    if (( ${#pcm[@]} )); then
        gawk 'BEGINFILE { if (ERRNO != "") { ++lost; nextfile } }
              FNR == 1 { if ($1 == "closed") ++closed; else ++busy }
              END { print "sound.closed\t" closed+0; print "sound.open\t" busy+0
                    print "sound.unreadable\t" lost+0 }' "${pcm[@]}"
    fi
}

snapshot() {
    local units=(uke-{userdata-accept,charge-protection,kernel-retention,ssc-root,ssc-sensors,adsp-audio,recovery-sync,control-flashlight}.service upower.service NetworkManager.service)
    local args=() unit
    for unit in "${units[@]}"; do
        args+=(-u "$unit")
        if [[ -r /sys/fs/cgroup/system.slice/$unit/memory.stat ]]; then
            memory_stat "${unit%.service}" < "/sys/fs/cgroup/system.slice/$unit/memory.stat"
        fi
    done
    presence
    memory | gawk -F '\t' '{ sum[$1]+=$2 } END { for (k in sum) print "memory." k "\t" sum[k] }'
    if timeout -k 1s 4s systemctl show -a -p Id,LoadState,SubState,ActiveState,Result,NRestarts,MemoryCurrent,MemoryPeak,CPUUsageNSec,ActiveEnterTimestampMonotonic,InactiveExitTimestampMonotonic,ExecMainStartTimestampMonotonic,ExecMainExitTimestampMonotonic \
            "${units[@]}" graphical.target | unit_fields; then
        emit units.query ok
    else
        emit units.query failed
    fi
    if timeout -k 1s 4s systemctl --failed --plain --no-legend --no-pager |
        gawk 'END{print "system.failed_units\t" NR}'; then
        emit system.query ok
    else
        emit system.query failed
    fi
    if timeout -k 1s 5s rpm -q --qf '%{NAME}\t%{VERSION}-%{RELEASE}\n' \
            uke-control uke-control-gui-qt uke-plasma-keyboard-rs uke-core-meta uke-recoveryctl \
            upower kwin plasma-workspace powerdevil wireplumber pipewire |
        gawk -F '\t' '$1 ~ /^(uke-(control|control-gui-qt|plasma-keyboard-rs|core-meta|recoveryctl)|upower|kwin|plasma-workspace|powerdevil|wireplumber|pipewire)$/ &&
            $2 ~ /^[A-Za-z0-9_.+~-]{1,64}$/ { print "rpm." $1 "\t" $2 }'; then
        emit rpm.query ok
    else
        emit rpm.query partial
    fi
    journal kernel 1800 -k -p warning
    journal desktop 3000 _SYSTEMD_USER_UNIT=plasma-kwin_wayland.service -p warning
    journal sleep 400 -u systemd-suspend.service -u systemd-logind.service
    journal service 1200 "${args[@]}"
    journal crash 100 -t systemd-coredump
}

prerequisites() {
    local tool
    for tool in sha256sum timeout journalctl jq gawk grep pgrep uname getconf rpm systemctl readlink sleep stat; do
        command -v "$tool" >/dev/null || abort missing_tool
    done
}

main() {
    set -euo pipefail
    export PATH=/usr/sbin:/usr/bin LC_ALL=C SYSTEMD_PAGER=cat
    umask 077
    shopt -s nullglob
    [[ $# == 2 || $# == 3 ]] || abort usage
    local release=$1 boot=$2 mode=${3:-snapshot}
    [[ $mode == snapshot || $mode == meter ]] || abort mode
    [[ $release =~ ^[0-9]+\.[0-9]+\.[0-9]+-[0-9]+-(unstable|senemos|senemos-development)$ ]] || abort release
    [[ $boot =~ ^[a-f0-9]{16}$ ]] || abort identity
    prerequisites
    guard "$release" "$boot"
    emit schema 2
    emit kernel "$release"
    emit guard verified
    emit mode "$mode"
    emit clk_tck "$(getconf CLK_TCK)"
    emit page_size "$(getconf PAGESIZE)"
    battery_sample before
    sample_stream "$mode" | sample_fields
    battery_sample after
    snapshot
    guard "$release" "$boot"
    uptime_stamp finished_cs
    emit complete 1
}

# When piped into bash -s, BASH_SOURCE can be unset.
if [[ ${BASH_SOURCE[0]-} == "$0" || -z ${BASH_SOURCE[0]-} ]]; then main "$@" 2>/dev/null; fi
