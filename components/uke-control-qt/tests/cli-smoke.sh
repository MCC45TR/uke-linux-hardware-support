#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
app=${1:?application path required}
export QT_QPA_PLATFORM=offscreen
help=$("$app" --help)
grep -Fq -- '--fixture <file>' <<< "$help"
grep -Fq -- '--display-overlay' <<< "$help"
help_all=$("$app" --help-all)
grep -Fq -- '-platform' <<< "$help_all"
version=$("$app" --version)
if [[ $# == 2 && $version != "uke-control-qt $2" ]]; then
    printf 'The compiled version differs from the project version\n' >&2
    exit 1
fi
[[ $("$app" -platform offscreen -hv) == "$version" ]]
[[ $("$app" --version -- --bad-option) == "$version" ]]
status=0
message=$("$app" --version --bad-option 2>&1) || status=$?
[[ $status -eq 1 && $message == *"Unknown option 'bad-option'."* ]]
status=0
message=$("$app" --topic 2>&1) || status=$?
[[ $status -eq 1 && $message == *"Missing value after '--topic'."* ]]
set +e
"$app" --fixture /dev/null >/dev/null 2>&1
status=$?
set -e
[[ $status -eq 64 ]] || { echo "Non-regular fixture was not rejected" >&2; exit 1; }
status=0
timeout 8s "$app" --display-overlay >/dev/null 2>&1 || status=$?
[[ $status -eq 77 ]] || { echo "Display overlay opened outside the Wayland session" >&2; exit 1; }
if [[ $(id -u) -eq 0 ]]; then
    set +e
    "$app" --start charge.status >/dev/null 2>&1
    status=$?
    set -e
    [[ $status -eq 77 ]] || { echo "Root GUI was not refused" >&2; exit 1; }
fi
