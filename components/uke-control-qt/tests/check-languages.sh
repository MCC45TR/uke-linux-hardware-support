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
for lang in "${locales[@]}"; do
    grep -Fq "Comment[$lang]=" data/org.uke.ControlQt.desktop
    grep -Fq "Keywords[$lang]=" data/org.uke.ControlQt.desktop
    # Turkish also retains some older keys. Every active widget key must be present.
    test -z "$(comm -23 <(applet_keys en_GB) <(applet_keys "$lang"))"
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
