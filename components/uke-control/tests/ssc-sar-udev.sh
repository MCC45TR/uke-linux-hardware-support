#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Host test. Pass the Fedora SensorProxy rule and the assembled Control rule.
# An optional third argument selects the usr directory of an extracted umockdev.
set -euo pipefail
umask 077
stock=$(realpath -e "${1:?80-iio-sensor-proxy.rules required}")
control=$(realpath -e "${2:?89-uke-native-proximity.rules required}")
mock=$(realpath -e "${3:-/usr}")
root=$(mktemp -d)
trap 'rm -r -- "$root"' EXIT
rules=$root/rules
mkdir "$rules"
cp "$stock" "$rules/80-iio-sensor-proxy.rules"
cp "$control" "$rules/89-uke-native-proximity.rules"
udevadm verify --resolve-names=never "$rules/89-uke-native-proximity.rules"

check() {
    local action=$1 parent=$2 name=$3 abi=$4 mode=$5 expected=$6
    local sys dir entry result
    sys=$(mktemp -d -p "$root")
    dir="$sys/devices/platform/$parent"
    entry="$dir/iio:device21"
    mkdir -p "$sys"/bus/{iio,platform} "$entry"
    ln -s /sys/bus/platform "$dir/subsystem"
    ln -s /sys/bus/iio "$entry/subsystem"
    printf 'MODALIAS=platform:ssc-sensors\n' >"$dir/uevent"
    printf 'MAJOR=248\nMINOR=21\nDEVNAME=iio:device21\n' >"$entry/uevent"
    printf '%s\n' "$name" >"$entry/name"
    if [[ $abi != absent ]]; then printf '%s\n' "$abi" >"$entry/ssc_proximity_input_abi"; fi
    printf '0\n' >"$entry/in_proximity_raw"
    : >"$rules/78-fixture.rules"
    case $mode in
        threshold) printf '1\n' >"$entry/in_proximity_nearlevel";;
        property) printf '%s\n' 'SUBSYSTEM=="iio", ENV{PROXIMITY_NEAR_LEVEL}="1"' >"$rules/78-fixture.rules";;
        mixed) printf '%s\n' 'SUBSYSTEM=="iio", ENV{IIO_SENSOR_PROXY_TYPE}+="iio-buffer-light"' >"$rules/78-fixture.rules";;
        raw) ;;
        *) return 1;;
    esac
    result=$(bwrap --unshare-all --die-with-parent --new-session --clearenv \
        --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/lib /lib --symlink usr/lib64 /lib64 \
        --ro-bind "$rules" /usr/lib/udev/rules.d --ro-bind "$sys" /fixture/sys --dir /sys \
        --ro-bind "$mock/bin/umockdev-wrapper" /wrapper \
        --ro-bind "$mock/lib64/libumockdev-preload.so.0" /mock/libumockdev-preload.so.0 \
        --proc /proc --dev /dev --tmpfs /run --tmpfs /etc --tmpfs /tmp --tmpfs /var \
        --setenv LC_ALL C --setenv PATH /usr/bin --setenv SYSTEMD_LOG_LEVEL warning \
        --setenv UMOCKDEV_DIR /fixture --setenv LD_LIBRARY_PATH /mock \
        /wrapper udevadm test --resolve-names=never --json=short --action="$action" \
        "/sys/devices/platform/$parent/iio:device21")
    jq -e --arg want "$expected" --arg action "$action" '
        .subsystem=="iio" and (.properties|index("ACTION="+$action)!=null) and
        ([.properties[]|select(startswith("IIO_SENSOR_PROXY_TYPE="))|ltrimstr("IIO_SENSOR_PROXY_TYPE=")]
          == if $want=="" then [] else [$want] end)
    ' <<<"$result" >/dev/null || {
        echo "Unexpected discovery result for $action $parent $name $abi $mode" >&2
        return 1
    }
}

parent=firmware:ssc-sensors
poll=iio-poll-proximity
for sensor in uke-ssc-sar uke-ssc-sar-sensor uke-ssc-sar-algo; do
    for action in add change remove; do check "$action" "$parent" "$sensor" 0 raw ""; done
    check add other "$sensor" 0 raw "$poll"
    check add "$parent" "$sensor" absent raw "$poll"
    check add "$parent" "$sensor" 0 threshold "$poll"
    check add "$parent" "$sensor" 0 property "$poll"
    check add "$parent" "$sensor" 0 mixed "iio-buffer-light $poll"
done
check add "$parent" uke-ssc-proximity 1 raw ""
check add "$parent" uke-ssc-proximity absent raw "$poll"
check add "$parent" other-proximity 0 raw "$poll"
echo "SSC proximity and SAR discovery passed"
