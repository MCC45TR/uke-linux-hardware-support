#!/usr/bin/env bash
set -euo pipefail

destination=${1:?Provide a fixture output directory}
cached=${2:-}
manifest=$(dirname -- "${BASH_SOURCE[0]}")/dictation-fixtures.tsv
dataset=https://huggingface.co/datasets/google/fleurs/resolve/437d9e667fa3a2a08a1957f810bf2c3b5050d221/data
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
install -d -- "$destination"

fetch() {
    curl -qfsSL --proto '=https' --proto-redir '=https' --connect-timeout 10 \
        --max-time 40 --max-filesize 9000000 "$@"
}

for lang in en_us tr_tr; do
    install -d -- "$destination/$lang"
    if [[ -n $cached ]]; then
        install -m644 -- "$cached/test-$lang.tsv" "$work/$lang.tsv"
    else
        fetch "$dataset/$lang/test.tsv" -o "$work/$lang.tsv"
        fetch --range 0-8388607 "$dataset/$lang/audio/test.tar.gz" -o "$work/$lang.tar.gz"
    fi
done

(
    cd -- "$work"
    sha256sum --strict --check <<'SUMS'
74c046239374deeb60fa63f258f907388093a32bcaa3140965f70ef05c79f7ca  en_us.tsv
52adb452a258976a2428da88fe7ac4d9bce27d4c10f9358ba3acf48a9b59577a  tr_tr.tsv
SUMS
)

while IFS=$'\t' read -r lang id audio checksum; do
    path="$destination/$lang/$audio"
    if [[ -n $cached ]]; then
        install -m644 -- "$cached/fixtures/$lang/$audio" "$path"
    else
        tar -xOzf "$work/$lang.tar.gz" --occurrence=1 "test/$audio" >"$path"
    fi
    printf '%s  %s\n' "$checksum" "$path" | sha256sum --strict --check >&2
    awk -F '\t' -v id="$id" -v audio="$audio" -v lang="$lang" \
        '$1 == id && $2 == audio && $4 != "" {print lang "\t" id "\t" audio "\t" $4; found++}
         END {exit found != 1}' "$work/$lang.tsv"
done <"$manifest" >"$destination/references.tsv"

cat >"$destination/NOTICE" <<'NOTICE'
Google FLEURS, Turkish (Turkey) and English (United States) test sets.
Source revision 437d9e667fa3a2a08a1957f810bf2c3b5050d221.
https://huggingface.co/datasets/google/fleurs
Licensed under Creative Commons Attribution 4.0 International.
https://creativecommons.org/licenses/by/4.0/

The recordings and normalized reference transcripts are used in package
tests. Locale, dataset item ID and source filename accompany each reference.
The recordings are not installed by the dictation package.
NOTICE
chmod 0644 "$destination/NOTICE"
