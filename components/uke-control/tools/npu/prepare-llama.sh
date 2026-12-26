#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-2.0-only
# The published Linux ARM64 Snapdragon release. Never execute during staging.
set -euo pipefail
umask 077
export LC_ALL=C
tag=b13548
digest=f1a9cce1ba5a8a85b0dc02343f94ef61683925fde3b27cf3afcfd55829ccdb94
url="https://github.com/ggml-org/llama.cpp/releases/download/$tag/llama-$tag-bin-linux-arm64-snapdragon.tar.gz"
die() { echo "$*" >&2; exit 1; }
(( EUID != 0 )) || die "Run as the desktop user."
(( $# <= 1 )) || die "Usage: $0 [local-archive.tar.gz]"
dest=${UKE_LLAMA_DIR:-$HOME/npu-runtime/llama-$tag}
[[ $dest == /* && $dest != *[:\;]* && $dest != */ ]] || die "Invalid runtime path."
[[ ! -e $dest && ! -L $dest ]] || die "Refusing to replace $dest"
parent=$(dirname -- "$dest")
mkdir -p -- "$parent"
work=$(mktemp -d "$parent/.llama-XXXXXXXX")
trap 'find "$work" -xdev -depth -delete' EXIT
if (( $# )); then
    [[ -f $1 ]] || die "Expected a local archive."
    cp -- "$1" "$work/dist.tar.gz"
else
    curl --fail --show-error --location --proto '=https' --proto-redir '=https' \
        --retry 2 --max-time 300 --output "$work/dist.tar.gz" "$url"
fi
(
    cd "$work"
    printf '%s  dist.tar.gz\n' "$digest" | sha256sum --strict --check -
    tar --no-same-owner --no-same-permissions -xzf dist.tar.gz
)
rt="$work/llama-$tag"
check_machine() {
    local header
    header=$(readelf -h "$rt/$1")
    [[ $header == *"Machine:"*"$2"* ]] || die "Unexpected target for $1"
}
for bin in llama-cli llama-server; do
    [[ -x $rt/bin/$bin ]] || die "Missing executable $bin"
    check_machine "bin/$bin" AArch64
done
for backend in cpu opencl hexagon; do
    check_machine "lib/libggml-$backend.so" AArch64
done
check_machine lib/libggml-htp-v73.so 'QUALCOMM DSP6'
# The backend dlopens the unversioned name. Keep Fedora's library and ABI.
if [[ -e /usr/lib64/libcdsprpc.so.1 && ! -e /usr/lib64/libcdsprpc.so ]]; then
    ln -s /usr/lib64/libcdsprpc.so.1 "$rt/lib/libcdsprpc.so"
fi
mv -nT -- "$rt" "$dest"
[[ ! -e $rt ]] || die "Destination changed during preparation."
printf 'Prepared %s\n' "$dest"
