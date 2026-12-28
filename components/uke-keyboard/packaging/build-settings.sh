#!/usr/bin/env bash
set -euo pipefail
out=$1
qml_dir=${2:-/usr/share/uke-plasma-keyboard-rs}
mkdir -p "$out"
"$(qtpaths6 --query QT_INSTALL_LIBEXECS)/moc" src/settings/main.cpp -o "$out/main.moc"
# Use the distribution compiler and hardening flags supplied by the RPM build.
${CXX:-g++} ${CXXFLAGS:-} -std=c++20 -fPIC -I"$out" \
    "-DUKE_VERSION=\"$(cat VERSION)\"" "-DUKE_QML_DIR=\"$qml_dir\"" \
    src/settings/main.cpp -o "$out/uke-keyboard-settings" ${LDFLAGS:-} \
    $(pkg-config --cflags --libs Qt6Widgets Qt6Quick Qt6DBus)
