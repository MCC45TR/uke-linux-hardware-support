#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-2.0-only
# Optional reference input for the b13548 Qwen3 tests. Never replace user data.
set -euo pipefail
umask 077
export LC_ALL=C
die() { echo "$*" >&2; exit 1; }
(( EUID )) || die "Run as a desktop user."
ocr=0
verify_only=0
if [[ ${1:-} == --ocr ]]; then ocr=1; shift; fi
if [[ ${1:-} == --verify ]]; then verify_only=1; shift; fi
(( $# == 0 )) || die "Usage: $0 [--ocr] [--verify]"
prepare() (
    repo=$1 rev=$2 file=$3 bytes=$4 sha=$5 dest=$6
    [[ $dest == /* && $dest != */ && ! -L $dest ]] || die "Invalid model path."
    verify() {
        [[ -f $1 && $(stat -c %s -- "$1") == "$bytes" ]] &&
            [[ $(sha256sum < "$1") == "$sha  -" ]]
    }
    if [[ -e $dest ]]; then
        verify "$dest" || die "Existing model differs from the reference. Refusing to replace it."
    else
        (( ! verify_only )) || die "Missing reference model."
        parent=$(dirname -- "$dest")
        mkdir -p -- "$parent"
        available=$(df -B1 --output=avail -- "$parent" | tail -1)
        (( available >= bytes + 4294967296 )) || die "Insufficient space for the model and 4 GiB reserve."
        tmp=$(mktemp -- "$parent/.uke-model-XXXXXXXX")
        trap 'rm -f -- "$tmp"' EXIT
        curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
            --max-time 600 --max-filesize "$bytes" --output "$tmp" \
            "https://huggingface.co/$repo/resolve/$rev/$file"
        verify "$tmp" || die "Reference model size or SHA-256 mismatch."
        ln -T -- "$tmp" "$dest"
    fi
    printf 'Verified %s\n' "$file"
)
if (( ocr )); then
    repo=ggml-org/Granite-Docling-258M-GGUF
    rev=684c1800c5fbd614e29b4d1a82177e6c122af1f3
    dir=${UKE_OCR_DIR:-$HOME/Models}
    file=granite-docling-258M-Q8_0.gguf
    prepare "$repo" "$rev" "$file" 177918144 \
        b687245c212b59da938e411e2d4485596cbaeed1ae52706582ac38ed6a970f76 "$dir/$file"
    prepare "$repo" "$rev" "mmproj-$file" 103769792 \
        3d440e65a91e640dc0a53897ad7897700c39324802aaff2072232b6f21d0cadb "$dir/mmproj-$file"
else
    file=Qwen3-1.7B-Q4_0.gguf
    prepare unsloth/Qwen3-1.7B-GGUF d7f544eead698dbd1f15126ef60b45a1e1933222 "$file" 1056782912 \
        c876f159707a4e4f70e045106c69db15bfc935a4981706fd4f65c6e7ea1e81c5 "${UKE_MODEL:-$HOME/Models/$file}"
fi
