#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# == 1 ]]; then
    plugin=$1
else
    [[ $# == 0 ]]
    IFS= read -r plugin
fi
[[ -s $plugin ]]
requirements=$(/usr/lib/rpm/rpmdeps --requires "$plugin" | sort -u)
grep -Eq '^libKSysGuardSystemStats[.]so[.]' <<< "$requirements"
grep -Eq '^libQt6Core[.]so[.]' <<< "$requirements"
while IFS= read -r requirement; do
    [[ -n $requirement ]]
    printf '(%s if ksystemstats)\n' "$requirement"
done <<< "$requirements"
