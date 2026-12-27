#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
root=${1:-}
applet=plasma_applet_org.senemos.uke.controls
metadata=src/plasma-applet/metadata.json
mapfile -t locales < <(jq -r '.KPlugin | keys[] | select(startswith("Name[")) | .[5:-1]' data/first-setup/apps/metadata.json)
test "${#locales[@]}" -ge 66
export LC_ALL=C
applet_keys() { grep "^msgid " "po/$1/$applet.po" | sort -u; }
# Both the topic title and the preview live in the main Qt domain.
splash_keys() {
    {
        grep -oE 'i18nd\("uke-control-qt", "[^"]+"\)' src/qml/SplashPanel.qml | cut -d'"' -f4
        grep '{"splash",' src/settings-topics.cpp | grep -oE 'i18n\("[^"]+"\)' | cut -d'"' -f2
    } | sort -u
}
mapfile -t splash < <(splash_keys)
test "${#splash[@]}" -ge 66
for lang in "${locales[@]}"; do
    grep -Fq "Comment[$lang]=" data/org.uke.ControlQt.desktop
    grep -Fq "Keywords[$lang]=" data/org.uke.ControlQt.desktop
    # Turkish also retains some older keys. Every active widget key must be present.
    test -z "$(comm -23 <(applet_keys en_GB) <(applet_keys "$lang"))"
    awk -F '"' 'NR == FNR { need[$0] = 1; next }
        /^msgid "/ { key = $2 }
        /^msgstr ".+"/ { delete need[key] }
        END { for (k in need) print FILENAME, "missing", k; exit length(need) != 0 }
    ' <(printf '%s\n' "${splash[@]}") "po/$lang/uke-control-qt.po"
    jq -e --arg lang "$lang" '.KPlugin["Description["+$lang+"]"] | length > 0' "$metadata" >/dev/null
    for domain in uke-control-qt "$applet" org.uke.plasmasetup.{apps,encryption,face}; do
        file="po/$lang/$domain.po"
        grep -Fq "\"Language: $lang\\n\"" "$file"
        msgfmt --check --check-format -o /dev/null "$file"
        if [[ -n $root ]]; then
            test -s "$root/usr/share/locale/$lang/LC_MESSAGES/$domain.mo"
        fi
    done
done
echo "Verified five translation catalogs in ${#locales[@]} locales."
