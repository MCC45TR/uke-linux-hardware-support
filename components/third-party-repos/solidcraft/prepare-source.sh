#!/usr/bin/env bash
set -Eeuo pipefail

version=${1:?Expected a stable upstream version}
digest=${2:?Expected the GitHub release asset SHA-256}
out=${3:?Expected a result directory}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && $digest =~ ^[0-9a-f]{64}$ ]]

component=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
asset="solidcraft-$version-linux-aarch64.rpm"
release="https://github.com/tangency-labs/solidcraft/releases/download/v$version"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -- "$out"

download() {
    curl --fail --silent --show-error --location --proto '=https' \
        --retry 2 --max-time 300 --max-filesize "$1" "$2" --output "$3"
}
download 131072 "$release/SHA256SUMS.txt" "$work/SHA256SUMS.txt"
published=$(awk -v asset="$asset" '$2 == asset || $2 == ("*" asset) { print $1 }' "$work/SHA256SUMS.txt")
[[ $published == "$digest" ]]
download 536870912 "$release/$asset" "$out/$asset"
printf '%s  %s\n' "$digest" "$out/$asset" | sha256sum --check --strict
[[ $(rpm -qp --queryformat '%{NAME} %{EPOCHNUM} %{VERSION} %{ARCH}' "$out/$asset") == "solidcraft 0 $version aarch64" ]]
rpm -qp --requires "$out/$asset" > "$work/upstream-requires"
while IFS= read -r requirement; do
    case "$requirement" in
        rpmlib\(*) continue ;;
        ''|*%*|*\\*) echo 'Unsupported upstream RPM dependency syntax' >&2; exit 1 ;;
    esac
    printf 'Requires:       %s\n' "$requirement"
done < "$work/upstream-requires" > "$work/spec-requires"

sed -e "s/@VERSION@/$version/g" -e "s/@UPSTREAM_SHA256@/$digest/g" \
    -e "/^@RPM_REQUIRES@\$/ {
        r $work/spec-requires
        d
    }" "$component/solidcraft.spec.in" > "$out/solidcraft.spec"
