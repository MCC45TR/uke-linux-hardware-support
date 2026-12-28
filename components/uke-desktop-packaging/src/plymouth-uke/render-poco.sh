#!/usr/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Source preparation only. Keep SVG loaders out of the initramfs.
set -euo pipefail
cd "$(dirname "$0")"
# At 8x the 96 px canvas has room for fractional top and bottom edges.
# Downsample coverage alone to keep the original yellow on every edge.
magick -background none -density 768 RSVG:poco-logo.svg -alpha extract \
    -resize 2496x -gravity center -background black -extent 2496x768 \
    -filter Box -resize '312x96!' -write mpr:coverage +delete \
    -size 312x96 'xc:#FFD403' mpr:coverage -compose CopyOpacity -composite \
    -strip -depth 8 PNG32:poco-logo.png
