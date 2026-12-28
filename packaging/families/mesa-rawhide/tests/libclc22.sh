#!/usr/bin/env bash
set -Eeuo pipefail
export LC_ALL=C
cd -- "$(dirname -- "$0")/.."
source scripts/libclc22.sh
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
reject() {
    if "$@" >/dev/null 2>&1; then
        echo "Unexpected success: $*" >&2
        exit 1
    fi
}
pair() {
    local suffix="|0|22.1.8|$1.fc46|libclc22-22.1.8-$1.fc46.src.rpm"
    printf '%s\n' "libclc22$suffix" > "$stage/libclc22"
    printf '%s\n' "libclc22-spirv$suffix" > "$stage/libclc22-spirv"
    cp scripts/libclc22-spirv.files "$stage/libclc22-files"
}
pair 6
[[ $(libclc22_evr "$stage") == 22.1.8-6.fc46 ]]
sed -i 's/|0|/|1|/' "$stage/libclc22"
reject libclc22_evr "$stage"
pair 6
sed -i 's/-6.fc46.src/-4.fc46.src/' "$stage/libclc22-spirv"
reject libclc22_evr "$stage"
pair 6
sed -i '1p' "$stage/libclc22"
reject libclc22_evr "$stage"
pair 6
sed -i '2d' "$stage/libclc22-files"
reject libclc22_evr "$stage"
pair 7
reject libclc22_evr "$stage"

# Exercise the actual signed builtins metadata, including unrelated Provides.
mkdir "$stage/keydb"
builtins=references/uke-mesa-libclc22-spirv-0.2.0-7.fc46.aarch64.rpm
mkdir -p "$stage/other/keydb"
reject verify_libclc22_rpm "$builtins" ../keys/fedora-46.asc "$stage/other"
reject verify_libclc22_rpm "$stage/input-missing" references/recipe/copr.asc "$stage/other"
verify_libclc22_rpm "$builtins" references/recipe/copr.asc "$stage"
for header in Provides Obsoletes; do
    rpm --dbpath "$stage/keydb" -qp "--${header,,}" "$builtins" |
        sed "s/^/$header: /"
done > "$stage/input"
rebind_libclc22 22.1.8-4.fc46 < "$stage/input" > "$stage/unchanged"
cmp "$stage/unchanged" "$stage/input"
sed 's/22\.1\.8-4\.fc46/22.1.8-6.fc46/g' "$stage/input" > "$stage/expected"
rebind_libclc22 22.1.8-6.fc46 < "$stage/input" | cmp - "$stage/expected"
reject rebind_libclc22 22.1.9-1.fc46 < "$stage/input"
reject rebind_libclc22 22.1.8-7.fc46 < "$stage/input"
sed '/^Obsoletes: libclc22-spirv /d' "$stage/input" > "$stage/missing"
reject rebind_libclc22 22.1.8-6.fc46 < "$stage/missing"
sed '/^Provides: libclc22-spirv /p' "$stage/input" > "$stage/dup"
reject rebind_libclc22 22.1.8-6.fc46 < "$stage/dup"
sed 's/22\.1\.8/22x1x8/g' "$stage/input" > "$stage/malformed"
reject rebind_libclc22 22.1.8-6.fc46 < "$stage/malformed"
echo 'LLVM 22 RPM metadata checks passed.'
