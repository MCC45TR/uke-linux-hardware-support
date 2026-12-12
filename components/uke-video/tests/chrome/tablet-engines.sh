#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# One read-only snapshot around a controlled Chrome measurement on POCO Pad X1.
set -Eeuo pipefail
export LC_ALL=C
[[ $# == 1 && $1 =~ ^[1-9][0-9]*$ ]] || { echo "Usage: $0 CHROME_GPU_PID" >&2; exit 2; }
[[ $EUID == 0 && $(uname -m) == aarch64 && $(getenforce) == Enforcing ]]
grep -zFxq xiaomi,uke /proc/device-tree/compatible
grep -zFxq qcom,sm7675 /proc/device-tree/compatible
seat=$(loginctl show-seat seat0 -p ActiveSession --value)
[[ -n $seat && $(loginctl show-session "$seat" -p LockedHint --value) == no ]]
uid=$(loginctl show-session "$seat" -p User --value)
[[ $uid =~ ^[0-9]+$ && $uid -ge 1000 ]]
# Anchor lookups to this procfs directory, including across a possible PID reuse.
cd "/proc/$1"
[[ $(stat -c%u .) == "$uid" && exe -ef /opt/google/chrome/chrome ]]
grep -azEq -- '(^| )--type=gpu-process( |$)' cmdline
[[ -r fdinfo/0 && -r fd/ && -r /proc/interrupts ]]

declare -a decoder=() encoder=()
for f in /sys/class/video4linux/video*/name; do
    [[ -r $f ]] || continue
    dir=${f%/name}
    [[ $dir/device/driver -ef /sys/bus/platform/drivers/qcom-iris ]] || continue
    case $(<"$f") in
        qcom-iris-decoder) decoder+=("/dev/${dir##*/}") ;;
        qcom-iris-encoder) encoder+=("/dev/${dir##*/}") ;;
    esac
done
(( ${#decoder[@]} == 1 && ${#encoder[@]} == 1 ))
[[ -c ${decoder[0]} && -c ${encoder[0]} && -c /dev/dri/renderD128 ]]
[[ /sys/class/drm/renderD128/device/driver -ef /sys/bus/platform/drivers/adreno ]]
read -r begin _ </proc/uptime
dec=0 enc=0 gpu=0 cdsp=0
declare -A clients=()
for fd in fd/*; do
    if [[ $fd -ef ${decoder[0]} ]]; then
        ((dec+=1))
    elif [[ $fd -ef ${encoder[0]} ]]; then
        ((enc+=1))
    elif [[ $fd -ef /dev/fastrpc-cdsp || $fd -ef /dev/fastrpc-cdsp-secure ]]; then
        ((cdsp+=1))
    elif [[ $fd -ef /dev/dri/renderD128 ]]; then
        # FD duplicates refer to the same DRM client and engine counter.
        read -r client busy < <(awk '
            $1=="drm-driver:" && $2=="msm"{ok=1}
            $1=="drm-client-id:" {id=$2}
            $1=="drm-engine-gpu:" && $3=="ns" {ns=$2}
            END{if (ok && id~/^[0-9]+$/ && ns~/^[0-9]+$/) print id, ns}
        ' "fdinfo/${fd##*/}")
        [[ $fd -ef /dev/dri/renderD128 ]]
        clients[$client]=$busy
        ((gpu+=1))
    fi
done
((gpu > 0))
printf 'chrome decoder_fds=%d encoder_fds=%d render_fds=%d cdsp_fds=%d\n' "$dec" "$enc" "$gpu" "$cdsp"
for client in "${!clients[@]}"; do
    printf 'drm client=%s gpu_ns=%s\n' "$client" "${clients[$client]}"
done
eva=/sys/bus/platform/devices/ab00000.qcom,cvp
if [[ $eva/driver -ef /sys/bus/platform/drivers/sm7675-eva ]]; then
    read -r dme <"$eva/dme_status"
    [[ $dme =~ ^result=-?[0-9]+\ frames=[0-9]+$ ]]
    printf 'eva bound %s\n' "$dme"
else
    echo 'eva unbound'
fi
for f in /sys/class/remoteproc/remoteproc*/name; do
    [[ -r $f ]] || continue
    case $(<"$f") in
        adsp|cdsp) printf 'remote %s %s\n' "$(<"$f")" "$(<"${f%/name}/state")" ;;
    esac
done
awk '
    NR==1 {n=NF; next}
    $NF ~ /^(iris|gpu-irq|ab00000.qcom,cvp|uke-eva-watchdog|msm-kms|dp_display_isr)$/ {
        name=($NF=="ab00000.qcom,cvp" ? "eva" : $NF)
        for (i=2;i<=n+1;i++) {
            if ($i!~/^[0-9]+$/) {invalid=1; exit}
            irq[name]+=$i
        }
    }
    END{
        if (invalid || !("iris" in irq) || !("gpu-irq" in irq)) exit 1
        for (k in irq) printf "irq %s %.0f\n",k,irq[k]
    }
' /proc/interrupts
[[ exe -ef /opt/google/chrome/chrome ]]
read -r end _ </proc/uptime
printf 'interval uptime_s=%s..%s\n' "$begin" "$end"
