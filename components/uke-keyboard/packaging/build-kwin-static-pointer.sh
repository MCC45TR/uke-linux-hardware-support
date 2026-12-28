#!/usr/bin/env bash
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
source_dir="$root/src/static_laptop/kwin"
output=$(realpath -m -- "${1:?Provide the directory for the KWin extension}")
mkdir -p -- "$output"
target=${CARGO_TARGET_DIR:-"$root/target"}
target=$(realpath -m -- "$target")
features=()
if [[ ${2:-} == --fixture && $# -eq 2 ]]; then
    features=(--features fixture)
elif (( $# != 1 )); then
    exit 2
fi
headers=${UKE_KWIN_INCLUDE:-/usr/include/kwin}
kf6=${UKE_KF6_INCLUDE:-/usr/include/KF6}
kwin_library=${UKE_KWIN_LIBRARY:-$(pkg-config --variable=libdir Qt6Core)/libkwin.so}
kde_version=$(<"$root/packaging/KWIN_VERSION")
grep -Fq "KWIN_VERSION_STRING(\"${kde_version}\")" "$headers/config-kwin.h"
moc="$(qtpaths6 --query QT_INSTALL_LIBEXECS)/moc"
qt_modules=(Qt6Core Qt6DBus Qt6Gui Qt6Qml Qt6Quick Qt6Widgets)
read -r -a qt_compile <<<"$(pkg-config --cflags "${qt_modules[@]}")"
read -r -a qt_link <<<"$(pkg-config --libs "${qt_modules[@]}")"
# Preserve the distribution build flags without evaluating shell syntax.
read -r -a cxx_flags <<<"${CXXFLAGS:--O2}"
read -r -a ld_flags <<<"${LDFLAGS:--Wl,-z,relro,-z,now}"
plugin_flags=("${cxx_flags[@]}" -std=c++23 -fPIC -shared -Wall -Wextra
              -ffunction-sections -fdata-sections "${ld_flags[@]}"
              "-Wl,-z,defs,--as-needed,--gc-sections")
includes=(-I"$output" -I"$target/cxxbridge" -I"$headers"
          -I"$kf6/KConfigCore" -I"$kf6/KConfig" -I"$kf6/KCoreAddons" -I"$kf6/KWindowSystem")
cd -- "$root"
cargo build --frozen --release --target-dir "$target" --package uke-kwin-static-pointer "${features[@]}"
"$moc" "${includes[@]}" "${qt_compile[@]}" "$source_dir/qt-adapter.cpp" -o "$output/qt-adapter.moc"
"${CXX:-c++}" "${plugin_flags[@]}" -Wl,--exclude-libs,ALL \
    "${includes[@]}" "${qt_compile[@]}" "$source_dir/qt-adapter.cpp" \
    "$target/release/libuke_kwin_static_pointer.a" "$kwin_library" -lKF6ConfigCore "${qt_link[@]}" \
    -o "$output/uke_static_pointer.so"
"$moc" "${includes[@]}" "${qt_compile[@]}" "$source_dir/effect-keyboard.cpp" -o "$output/effect-keyboard.moc"
"${CXX:-c++}" "${plugin_flags[@]}" "${includes[@]}" "${qt_compile[@]}" \
    "$source_dir/effect-keyboard.cpp" "$kwin_library" -lKF6ConfigCore "${qt_link[@]}" \
    -o "$output/uke_effect_keyboard.so"
