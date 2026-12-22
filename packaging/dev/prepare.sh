#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Recreate the Dev spec and sources from the signed predecessor RPMs.
set -euo pipefail
[[ $# == 3 ]] || { echo 'Usage: prepare.sh PACKAGE VERIFIED_SOURCE_DIRECTORY NEW_DIRECTORY' >&2; exit 64; }
name=$1
case $name in uke-core-meta|uke-firmware|uke-control|uke-firmware-303060|uke-firmware-4040) ;; *) exit 64;; esac
here=$(dirname "$(realpath "$0")")
data="$here/../../components/uke-control/packaging/dev"
input=$(realpath -e "$2")
mkdir "$3"
cd "$3"
mkdir SPECS SOURCES
case $name in
    uke-firmware-303060|uke-firmware-4040)
        version=3.0.306.0
        [[ $name != uke-firmware-4040 ]] || version=4.0.4.0
        cp "$here/uke-firmware/${name#uke-firmware-}/$name.spec" SPECS/
        awk -v v="OS$version." 'index($1,v)==1' "$data/archives" >SOURCES/archives
        awk -v v="OS$version." 'index($1,v)==1' "$data/profiles" >SOURCES/images
        exit 0;;
esac
(cd "$input"; sha256sum --strict -c "$here/$name/inputs")
read -r _ file < "$here/$name/inputs"
rpm2cpio "$input/$file" | (cd SOURCES; cpio -idm --quiet --no-preserve-owner)
patch --fuzz=0 --forward --batch "SOURCES/$name.spec" < "$here/$name/changes.patch"
output=$name
if [[ $name == uke-control ]]; then
    read -r _ cbor < <(tail -1 "$here/$name/inputs")
    rpm2cpio "$input/$cbor" | (cd SOURCES; cpio -idm --quiet --no-preserve-owner '*libcbor-*.rpm')
    test -s SOURCES/libcbor-0.15.0-1.fc46.aarch64.rpm
    cp "$here/$name"/{dev-command,uke-dev.patch,waydroid-media-requires.sh,unified-root.patch,cover-resume.patch,transfer.patch,session-alarm.patch,touch-wake.patch} \
        "$here/../../components/uke-control/ukectl/src/install_profile/unified.rs" "$here/../../components/uke-control/ukectl/src/dock/"{cover,transfer}.rs \
        "$data"/{archives,profiles,firmware-import,76-uke-mi-fc2.rules} SOURCES/
elif [[ $name == uke-core-meta ]]; then
    install -m644 "$here/../../components/uke-desktop-metas/src/plasma.json" SOURCES/plasma.json
    desktop="$here/../../components/uke-desktop-metas"
    install -m644 "$desktop"/src/sidebar/{uke-settings-sidebar,activate,qmldir,ItemDelegate.qml} SOURCES/
    install -m644 "$desktop"/src/{lockscreen-image.cpp,uke-lockscreen-panel.sh,uke-lockscreen.conf,uke-lockscreen.json,uke-lockscreen-attribution,uke-kicker-extra-favoritesrc,70-uke-login-order.conf,70-uke-login-tablet.conf,kwinrc} "$desktop/tests/lockscreen-panel.sh" SOURCES/
elif [[ $name == uke-firmware ]]; then
    output=uke-firmware-303040
fi
mv "SOURCES/$name.spec" "SPECS/$output.spec"
