#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 3 ]]; then
    printf 'Usage: %s CONTROL_3.1.2_SRPM CHECKED_NT36532_LINUX_LAYOUT OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
repo=$(git -C "$packaging" rev-parse --show-toplevel)
previous=$(realpath -e -- "$1")
layout=$(realpath -e -- "$2")
output=$(realpath -m -- "$3")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]

previous_hash=225edf0a9ea3452f3f0abcf8be0b4c910b267637879cbc3d1bc387fc51fb04ca
layout_hash=07b8ed811007fc051a3b980a3698d6ef618be81c6b0debe3fafbb6c93be3ab14
rust_hash=9cecd49245891475a0735ff74eb8baedb2566c0162490645991013e47c4eda74
touch=4b699fdff2b760a5804fe16ac295f5330be5d36d

work=$(mktemp -d)
packed=
trap 'find "$work" -depth -delete; if [[ -n $packed ]]; then unlink "$packed"; fi' EXIT
mkdir -p "$work"/{SOURCES,SPECS,SRPMS,archive}

printf '%s  %s\n%s  %s\n' "$previous_hash" "$previous" "$layout_hash" "$layout" | sha256sum -c --strict
rpm2cpio "$previous" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
archive=$work/SOURCES/ukectl-rust-startup.tar.xz
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$rust_hash" "$archive" | sha256sum -c --strict --quiet
tar -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
for manifest in "$crate/Cargo.toml" "$crate/tools/speaker-runtime/Cargo.toml" "$crate/tools/fastrpc-integration/Cargo.toml"; do
    test "$(grep -Fxc 'version = "3.1.2"' "$manifest")" = 1
    sed -i 's/^version = "3\.1\.2"$/version = "3.1.3"/' "$manifest"
done
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
read -r next_rust_hash _ < <(sha256sum "$archive")

touch_archive=$work/SOURCES/uke-control-nt36532-rust.tar.xz
touch_root=$work/archive/uke-touch-thp
mkdir -p "$touch_root/reference"
git -C "$repo" archive "$touch:components/uke-control/touch-thp-runtime" | tar -xf - -C "$touch_root"
test "$(grep -Fxc 'version = "3.0.0"' "$touch_root/Cargo.toml")" = 1
sed -i 's/^version = "3\.0\.0"$/version = "3.1.3"/' "$touch_root/Cargo.toml"
install -m644 "$layout" "$touch_root/reference/linux-layout.c"
(
    cd "$touch_root"
    find Cargo.toml reference src tests -type f -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS
)
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$touch_archive" -C "$work/archive" uke-touch-thp
read -r touch_hash _ < <(sha256sum "$touch_archive")

test "$(grep -Fxc '%global uke_control_version 3.1.2' "$spec")" = 1
test "$(grep -Fc "$rust_hash" "$spec")" = 1
test "$(grep -Fxc 'Source147: uke-control-adreno-rust.tar.xz' "$spec")" = 1
test "$(grep -Ec '^g\+\+ .* -o uke-touch-thp ' "$spec")" = 1
test "$(grep -Fxc 'install -Dm755 uke-touch-thp %{buildroot}/usr/libexec/senemos-uke/uke-touch-thp' "$spec")" = 1
legacy_assignment="timeout 15 bash -c 'ulimit -v 262144; exec ./touch-assignment-contract'"
test "$(grep -Fxc "$legacy_assignment" "$spec")" = 1

touch_prep=$work/touch-prep
cat > "$touch_prep" <<'EOF'
(
cd %{_builddir}
echo TOUCH_ARCHIVE_HASH "%{SOURCE148}" | sha256sum -c --strict
tar -xJf "%{SOURCE148}"
cd uke-touch-thp
sha256sum --check --strict --quiet SHA256SUMS
%cargo_prep
)
EOF
sed -i "s/TOUCH_ARCHIVE_HASH/$touch_hash/" "$touch_prep"
touch_tests=$work/touch-tests
cat > "$touch_tests" <<'EOF'
(
reference="$PWD/touch-runtime/legacy/src/upstream/nt36532-thp"
cd %{_builddir}/uke-touch-thp
(cd "$reference"; sha256sum --check --strict --quiet <<'UKE_TOUCH_REFERENCE'
7619b12a440be1f64cacb47b4b617fcfcf4486853822323f8d143c6e73aba9b1  nvt_touch_core.cpp
473a2b7b71cea8f7143706ac563c6c9b81be1b31e51d841dec37a404c2c1ee94  nvt_touch_core.hpp
UKE_TOUCH_REFERENCE
)
gcc -std=c11 -O2 -Wall -Wextra -Werror reference/linux-layout.c -o linux-layout
./linux-layout
cargo test --offline --release --lib -- --test-threads=1
g++ -std=c++20 -O2 -Wall -Wextra -Werror -I"$reference" tests/reference-frames.cpp "$reference/nvt_touch_core.cpp" -o nvt-reference
UKE_THP_REFERENCE="$PWD/nvt-reference" cargo test --offline --release --test reference_frames -- --ignored
binary=%{buildroot}/usr/libexec/senemos-uke/uke-touch-thp
result=0
"$binary" --invalid-route > cli.out 2>&1 || result=$?
test "$result" -eq 1
grep -Fx 'Usage: uke-touch-thp --daemon | --live-lab | --probe-game-rates' cli.out
readelf -h "$binary" | grep -F AArch64
readelf -d "$binary" > thp-linkage.txt
! grep -F libstdc++ thp-linkage.txt
printf 'Rust NT36532 runtime matched the original slot and coordinate fixture on ARM64\n'
)
EOF

awk -v touch_prep="$touch_prep" -v touch_tests="$touch_tests" -v legacy_assignment="$legacy_assignment" '
    function emit(path, line) {
        while ((getline line < path) > 0)
            print line
        close(path)
    }
    /^Source147: / { print; print "Source148: uke-control-nt36532-rust.tar.xz"; next }
    /^%prep$/ { print; emit(touch_prep); next }
    /^g\+\+ .* -o uke-touch-thp / {
        print "(cd %{_builddir}/uke-touch-thp; cargo build --offline --release --bin uke-touch-thp)"
        next
    }
    /^install -Dm755 uke-touch-thp / {
        print "install -Dm755 %{_builddir}/uke-touch-thp/target/release/uke-touch-thp %{buildroot}/usr/libexec/senemos-uke/uke-touch-thp"
        print "cmp %{_builddir}/uke-touch-thp/target/release/uke-touch-thp %{buildroot}/usr/libexec/senemos-uke/uke-touch-thp"
        next
    }
    $0 == legacy_assignment { print; emit(touch_tests); next }
    { print }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
sed -i -e 's/^%global uke_control_version 3\.1\.2$/%global uke_control_version 3.1.3/' \
    -e "s/$rust_hash/$next_rust_hash/" \
    -e '/^%changelog$/a\* Mon Nov 30 2026 Uke Linux Maintainers - 3.1.3-1\n- Use the Rust NT36532 touch fallback under the existing service and command.\n' \
    "$spec"
test "$(grep -Fc 'Rust NT36532 runtime matched the original slot and coordinate fixture' "$spec")" = 1
test "$(grep -Fc '%{SOURCE148}' "$spec")" = 2

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.1.3-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
