#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Build synthetic samples on the development PC only. Use the locked, cached crates.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
media=$(dirname "$here")/Cargo.toml
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cd "$work"
api=$(cargo metadata --format-version 1 --locked --offline --manifest-path "$media" |
    jq -er '.packages[] | select(.name == "openjoc-api") | .manifest_path')
cp "$(dirname "$api")/tests/fixtures/timestamps.ec3" joc.ec3
echo '29f1dabc13c6e4faff42dee1e18419309e48503d8f18c00e596088838d5585a4  joc.ec3' | sha256sum -c --strict
ffmpeg -v error -f lavfi -i testsrc2=s=128x72:r=2:d=2 -pix_fmt yuv420p10le \
    -color_trc smpte2084 -colorspace bt2020nc -color_primaries bt2020 -c:v libaom-av1 -cpu-used 8 -g 1 -f obu base.obu
cargo run --offline --locked --manifest-path "$here/Cargo.toml"
ffmpeg -v error -i dv.obu -c copy dv.mkv
# Fedora's FFmpeg can copy a container track even when the raw E-AC-3 decoder
# is absent. Fill six known 4096-byte blocks at 32 ms intervals in a test mux.
ffmpeg -v error -i dv.mkv -f lavfi -i anullsrc=sample_rate=48000:channel_layout=stereo \
    -af 'asetnsamples=n=1024,asetpts=N*1.5' -frames:a 6 -c:v copy -c:a pcm_s16le -write_crc32 0 template.mkv
node <<'JS'
const fs=require('node:fs'), assert=require('node:assert/strict')
const mux=fs.readFileSync('template.mkv'), sample=fs.readFileSync('joc.ec3')
const codec=mux.indexOf('A_PCM/INT/LIT')
assert.ok(codec>=0)
mux.fill(0,codec,codec+13)
mux.write('A_EAC3',codec)
let pos=0
for(let k=0; k<6;k++) {
    pos=mux.indexOf(Buffer.alloc(4096),pos)
    assert.ok(pos>=0)
    sample.copy(mux,pos,k*4096,(k+1)*4096)
    pos+=4096
}
fs.writeFileSync('both.mkv',mux)
JS
ffmpeg -v error -i both.mkv -map 0:1 -c:a copy -f data pipe:1 | cmp joc.ec3 -
UKE_MEDIA_FIXTURES="$work" cargo test --locked --offline --manifest-path "$media" --lib -- --include-ignored
