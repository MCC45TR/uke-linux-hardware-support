#!/usr/bin/env bash
set -Eeuo pipefail

version=${1:?Expected a stable upstream version}
digest=${2:?Expected the GitHub release asset SHA-256}
out=${3:?Expected a result directory}
cache=${4:-}
export LC_ALL=C
umask 077
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && $digest =~ ^[0-9a-f]{64}$ ]]

component=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
asset="solidcraft-$version-linux-aarch64.rpm"
release="https://github.com/tangency-labs/solidcraft/releases/download/v$version"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -- "$out"

download() {
    local name=${2##*/}
    if [[ -n $cache ]]; then
        [[ -f $cache/$name && ! -L $cache/$name && $(stat -c %s -- "$cache/$name") -le $1 ]]
        cp --reflink=auto -- "$cache/$name" "$3"
        return
    fi
    curl --disable --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
        --retry 2 --max-time 300 --max-filesize "$1" "$2" --output "$3"
}
download 131072 "$release/SHA256SUMS.txt" "$work/SHA256SUMS.txt"
published=$(awk -v asset="$asset" '$2 == asset || $2 == ("*" asset) { print $1 }' "$work/SHA256SUMS.txt")
[[ $published == "$digest" ]]
download 536870912 "$release/$asset" "$out/$asset"
printf '%s  %s\n' "$digest" "$out/$asset" | sha256sum --check --strict
[[ $(rpm -qp --queryformat '%{NAME} %{EPOCHNUM} %{VERSION} %{ARCH}' "$out/$asset") == "solidcraft 0 $version aarch64" ]]
# The published archive is data. Do not execute its maintainer scripts.
# Refuse links, special files, unusual permissions and out-of-tree payloads.
rpm -qp --qf '[%{FILENAMES}\t%{FILEMODES:perms}\t%{FILEUSERNAME}\t%{FILEGROUPNAME}\t%{FILECAPS}\n]' "$out/$asset" |
    awk -F '\t' '
        NF!=5 || $1 !~ /^[-+[:alnum:]_.\/]+$/ || $1 !~ "^/usr/(bin|lib/solidcraft|share)(/|$)" || $1 ~ /\/[.][.]?(\/|$)|\/\// ||
        $2 !~ /^(-rw-r--r--|-rwxr-xr-x|drwxr-xr-x)$/ || $3!="root" || $4!="root" ||
        $5!="(none)" || seen[$1]++ { bad=1 }
        END { exit !NR || bad }
    '
rpm -qp --requires "$out/$asset" > "$work/upstream-requires"
safe_requirement='^[[:alnum:]_+./:() =<>-]+$'
while IFS= read -r requirement; do
    case "$requirement" in
        rpmlib\(*) continue ;;
        ''|*%*|*\\*) echo 'Unsupported upstream RPM dependency syntax' >&2; exit 1 ;;
    esac
    [[ $requirement =~ $safe_requirement ]] || { echo 'Unsupported RPM requirement' >&2; exit 1; }
    printf 'Requires:       %s\n' "$requirement"
done < "$work/upstream-requires" > "$work/spec-requires"

sed -e "s/@VERSION@/$version/g" -e "s/@UPSTREAM_SHA256@/$digest/g" \
    -e "/^@RPM_REQUIRES@\$/ {
        r $work/spec-requires
        d
    }" "$component/solidcraft.spec.in" > "$out/solidcraft.spec"
