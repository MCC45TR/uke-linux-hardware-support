#!/usr/bin/bash
# QQmlApplicationEngine resolves i18n/qml_<locale>.qm next to KeyboardPanel.qml.
set -euo pipefail
dest=$1
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
install -d "$dest"
lupdate-qt6 qml/*.qml -locations none -no-obsolete -ts "$tmp/current.ts"
lconvert-qt6 -i "$tmp/current.ts" -o "$tmp/current.po"
keys() {
    awk '/^msgctxt / {ctx=$0} /^msgid "./ {print ctx, $0}' "$1" | LC_ALL=C sort
}
keys "$tmp/current.po" >"$tmp/source"
test -s "$tmp/source"
for file in qml/i18n/*.po; do
    locale=${file##*/}
    qm="$dest/qml_${locale%.po}.qm"
    lconvert-qt6 -i "$file" -o "$qm"
    lconvert-qt6 -i "$qm" -o "$tmp/result.po"
    keys "$tmp/result.po" >"$tmp/translated"
    diff -u "$tmp/source" "$tmp/translated"
done
