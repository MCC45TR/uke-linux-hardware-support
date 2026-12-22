#!/usr/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
set -euo pipefail
src=$(realpath -e "${1:?prepared camera source directory required}")/src
out=${2:?output directory required}
mkdir -p "$out"
out=$(realpath -e "$out")
cd "$(dirname "$0")"
motion=$src/meeting/eis-motion-reference
read -ra flags <<< "$(pkg-config --cflags Qt6Gui opencv4)"
read -ra libs <<< "$(pkg-config --libs Qt6Gui opencv4)"
cxx=("${CXX:-g++}" -std=c++20 -O2 -I"$src" -I"$motion" "${flags[@]}")
"${cxx[@]}" camera-lens-calibration.cpp "${libs[@]}" -o "$out/camera-lens-calibration"
"${cxx[@]}" camera-axis-images.cpp camera-axis-calibration.cpp gyro-log.cpp \
    "$motion/gyro-scan.cpp" "$motion/motion.cpp" "$src/plasmacamera/documentprocessing.cpp" \
    "${libs[@]}" -o "$out/camera-axis-images"
