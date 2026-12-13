#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C.UTF-8

helper=${1:?Provide the dictation executable}
model=${2:?Provide the dictation model directory}
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT

normalize() {
    if [[ $1 == tr_tr ]]; then
        sed -E "s/İ/i/g; s/I/ı/g; s/['’]//g; s/[^[:alnum:]]+/ /g; s/.*/\\L&/"
    else
        sed -E "s/['’]//g; s/[^[:alnum:]]+/ /g; s/.*/\\L&/"
    fi
}

score() {
    awk -v expected="$1" -v actual="$2" '
        function min(a,b) {return a < b ? a : b}
        BEGIN {
            n = split(expected, reference);
            m = split(actual, decoded);
            if (n < 1 || m < 1) exit 1;
            for (j = 0; j <= m; j++) distance[0,j] = j;
            for (i = 1; i <= n; i++) {
                distance[i,0] = i;
                for (j = 1; j <= m; j++) {
                    distance[i,j] = min(min(distance[i-1,j], distance[i,j-1]) + 1,
                        distance[i-1,j-1] + (reference[i] != decoded[j]));
                }
            }
            print distance[n,m], n;
        }'
}

fixtures="$model/fixtures"
declare -A edits clips words
failed=0
while IFS=$'\t' read -r locale id audio expected; do
    sox -D "$fixtures/$locale/$audio" -b 16 -e signed-integer -L -c 1 -r 16000 -t raw "$work/test.pcm"
    actual=$(timeout 45s "$helper" --decode-pcm "$model" "$locale" <"$work/test.pcm")
    expected=$(normalize "$locale" <<<"$expected")
    actual=$(normalize "$locale" <<<"$actual")
    if result=$(score "$expected" "$actual"); then
        read -r mistakes count <<<"$result"
    else
        mistakes=$(wc -w <<<"$expected")
        count=$mistakes
    fi
    printf 'FLEURS %s %s: %d word errors over %d reference words\n' "$locale" "$id" "$mistakes" "$count"
    edits[$locale]=$((${edits[$locale]:-0} + mistakes))
    clips[$locale]=$((${clips[$locale]:-0} + 1))
    words[$locale]=$((${words[$locale]:-0} + count))
    if (( count == 0 || mistakes * 2 > count )); then
        failed=1
    fi
done <"$fixtures/references.tsv"

for locale in en_us tr_tr; do
    awk -v locale="$locale" -v clips="${clips[$locale]:-0}" \
        -v edits="${edits[$locale]:-0}" -v words="${words[$locale]:-0}" '
        BEGIN {
            if (clips < 3 || words == 0) exit 1;
            printf "FLEURS %s: %d clips, word error rate %.1f%%\n", locale, clips, 100*edits/words;
            exit edits*4 > words;
        }' || failed=1
done
test -z "$(head -c 64000 /dev/zero | "$helper" --decode-pcm "$model" tr_TR)"
test "$failed" = 0
