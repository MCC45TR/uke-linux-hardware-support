#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
cd "${1:?Plasma selection source directory}"
profile=src/plasma.json
spec=packaging/uke-desktop-metas.spec

# The embedded spec and manifest are checked together by plasma-profile.sh.
jq -e '.package == "uke-kde-plasma-meta" and
    (.packages | type == "array" and index("kscreen") != null and index("krdp") == null) and
    .automatic_session_or_display_configuration == false' "$profile" >/dev/null
[[ $(grep -Fxc 'Requires: kscreen' "$spec") == 1 ]]
! grep -Eq '^(Requires|Recommends):[[:space:]]+krdp([[:space:]]|$)' "$spec"
sed -i '/^Requires: kscreen$/i Recommends: krdp' "$spec"
jq '.packages |= (index("kscreen") as $pos | .[:$pos] + ["krdp"] + .[$pos:])' "$profile" > "$profile.new"
mv "$profile.new" "$profile"
