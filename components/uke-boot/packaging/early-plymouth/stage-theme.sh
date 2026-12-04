#!/usr/bin/bash
set -Eeuo pipefail

if (( $# != 4 )); then
    echo 'Usage: stage-theme.sh legacy.rpm dracut-directory theme-root patch-directory' >&2
    exit 64
fi
archive=$(realpath -e "$1")
dracut=$(realpath -e "$2")
root=$3
patches=$(realpath -e "$4")
theme=usr/share/plymouth/themes/senemos-uke
plugin=usr/lib64/plymouth/uke-physical.so
dropin=usr/lib/systemd/system/plymouth-start.service.d/50-uke-theme.conf
printf '%s  %s\n' df84d0a4711c922a0b5cfa1134478be534af441af3cd5fc8673c6d0de60b735e "$archive" | sha256sum --check --strict
mkdir "$root"
rpm2cpio "$archive" | (
    cd "$root"
    cpio -idm --quiet --no-absolute-filenames --no-preserve-owner \
        "./$theme/*" "./$plugin" "./$dropin" "./usr/share/licenses/uke-plymonth/*"
)
for path in "$theme/senemos-uke.plymouth" "$theme/fedora-logo.png" "$theme/xiaomi-logo.png" \
    "$theme/progress-cap.png" "$theme/progress-center.png" "$theme/progress-track.png" "$plugin" "$dropin"; do
    [[ -s $root/$path && ! -L $root/$path ]]
done
readelf -h "$root/$plugin" | grep -E 'Machine:.*AArch64' > /dev/null

module=$dracut/modules.d/45plymouth
cp /usr/libexec/plymouth/plymouth-populate-initrd "$module/uke-populate-initrd"
patch --batch --fuzz=0 "$module/module-setup.sh" "$patches/module-setup.patch"
patch --batch --fuzz=0 "$module/uke-populate-initrd" "$patches/uke-populate-initrd.patch"
bash -n "$module/module-setup.sh"
bash -n "$module/uke-populate-initrd"
chmod +x "$module/uke-populate-initrd"
