#!/usr/bin/env bash
# Host fixture: real RPM scriptlets and Fedora's original theme selector.
set -Eeuo pipefail
package=$(realpath "${1:?binary theme RPM}")
name=$(rpm -qp --qf '%{NAME}' "$package")
version=$(rpm -qp --qf '%{VERSION}' "$package")
rpm -qp --requires "$package" | grep -Fxq plymouth-plugin-label
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
mkdir -p "$stage/payload" "$stage/config" "$stage/policy"
rpm2cpio "$package" >"$stage/payload.cpio"
(cd "$stage/payload"; cpio -idm --quiet <"$stage/payload.cpio")
export PLYMOUTH_DATADIR="$stage/payload/usr/share"
export PLYMOUTH_CONFDIR="$stage/config/"
export PLYMOUTH_POLICYDIR="$stage/policy/"
export PLYMOUTH_PLUGIN_PATH="$stage/payload/usr/lib64/plymouth/"
mkdir -p "$PLYMOUTH_PLUGIN_PATH"
# The selector checks module availability without loading it.
touch "${PLYMOUTH_PLUGIN_PATH}fixture.so"
export PATH="/usr/sbin:$PATH"
for theme in bgrt custom; do
    mkdir -p "$PLYMOUTH_DATADIR/plymouth/themes/$theme"
    printf '[Plymouth Theme]\nModuleName=fixture\n' >"$PLYMOUTH_DATADIR/plymouth/themes/$theme/$theme.plymouth"
done
printf '[Daemon]\nTheme=bgrt\n' >"$stage/policy/plymouthd.defaults"
printf '[Daemon]\nDeviceScale=2\n' >"$stage/config/plymouthd.conf"
if [[ $name == uke-core-meta ]]; then
    for phase in PREIN POSTTRANS; do
        rpm -qp --qf "%{$phase}\n" "$package" |
            sed -e "s|/run/uke-core-meta-plymouth-restore|$stage/restore|g" \
                -e "s|/etc/plymouth/plymouthd.conf|$stage/config/plymouthd.conf|g" >"$stage/$phase"
    done
    cp "$stage/POSTTRANS" "$stage/post"
    sh "$stage/PREIN" 2
else
    rpm -qp --qf '%{POSTIN}\n' "$package" >"$stage/post"
fi
rpm -qp --qf '%{PREUN}\n' "$package" | sed '/^$/,$d' >"$stage/preun"
sh "$stage/post" 1
[[ $(plymouth-set-default-theme) == senemos-uke ]]
grep -Fxq DeviceScale=2 "$stage/config/plymouthd.conf"
sh "$stage/preun" 1
[[ $(plymouth-set-default-theme) == senemos-uke ]]
sh "$stage/preun" 0
[[ $(plymouth-set-default-theme) == bgrt ]]
plymouth-set-default-theme custom
sh "$stage/post" 2
sh "$stage/preun" 0
[[ $(plymouth-set-default-theme) == custom ]]
theme="$PLYMOUTH_DATADIR/plymouth/themes/senemos-uke"
[[ $(identify -format '%wx%h' "$theme/xiaomi-logo.png") == 312x312 ]]
[[ $(identify -format '%wx%h' "$theme/fedora-logo.png") == 427x120 ]]
for item in start:boot poweroff:shutdown reboot:reboot halt:shutdown; do
    unit=${item%%:*}; mode=${item#*:}
    config="$stage/payload/usr/lib/systemd/system/plymouth-$unit.service.d/50-uke-theme.conf"
    if [[ $name == uke-plymonth && $version == 1.0.* ]]; then
        grep -Fxq Environment=PLYMOUTH_FORCE_SCALE=1 "$config"
    else
        ! grep -Fq PLYMOUTH_FORCE_SCALE "$config"
    fi
    grep -Fxq "ExecStart=/usr/bin/plymouthd --mode=$mode --pid-file=/run/plymouth/pid --attach-to-session --graphical-boot" "$config"
done
! rpm -qpl "$package" | grep -Eq '(^/boot/|[.]py[co]?$|/dev/|/dracut/|/nabu)'
printf '%s\n' 'PASS: real RPM activation, upgrade/removal, custom-theme preservation, artwork and service modes.'
