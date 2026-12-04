#!/usr/bin/bash
set -Eeuo pipefail
export LC_ALL=C

if (( $# != 4 )); then
    echo 'Usage: export-srpm.sh signed-source.rpm expected-sha256 package result-directory' >&2
    exit 64
fi
source_rpm=$(realpath -e "$1")
expected_sha=$2
package=$3
result=$4
workspace=$(mktemp -d)
trap 'rm -rf -- "$workspace"' EXIT

printf '%s  %s\n' "$expected_sha" "$source_rpm" | sha256sum -c --strict
[[ ! -e $result && ! -L $result ]]
rpm2cpio "$source_rpm" > "$workspace/source.cpio"
cpio -t --quiet < "$workspace/source.cpio" > "$workspace/members"
awk '{ sub(/^\.\//, ""); } NF != 1 || /[^A-Za-z0-9_.+-]/ || /^\.{1,2}$/ || seen[$0]++ { exit 1 }' "$workspace/members"
test "$(grep -c '\.spec$' "$workspace/members")" = 1
mkdir "$result"
(cd "$result"; cpio -idm --quiet --no-absolute-filenames --no-preserve-owner < "$workspace/source.cpio")
test -s "$result/$package.spec"
if find "$result" -mindepth 1 ! -type f -print | grep -q .; then
    echo 'Expected flat regular source files' >&2
    exit 1
fi
