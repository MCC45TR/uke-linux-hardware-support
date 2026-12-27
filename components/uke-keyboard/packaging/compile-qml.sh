#!/usr/bin/bash
# Keep the sources alongside the bytecode for Qt upgrades and cache misses.
set -euo pipefail
compiler="$(qtpaths6 --query QT_INSTALL_LIBEXECS)/qmlcachegen"
cd "$1"
for file in *.qml *.js; do
    # Match the time RPM will record, even when it clamps newer sources.
    if [[ -n ${SOURCE_DATE_EPOCH:-} && $(stat -c %Y "$file") -gt $SOURCE_DATE_EPOCH ]]; then
        touch -d "@$SOURCE_DATE_EPOCH" "$file"
    fi
    "$compiler" --only-bytecode "$file" -o "${file}c"
    # Qt can also emit compiler diagnostics. They are not runtime inputs.
    rm -f -- "${file}c.aotstats"
    chmod 0644 "${file}c"
done
