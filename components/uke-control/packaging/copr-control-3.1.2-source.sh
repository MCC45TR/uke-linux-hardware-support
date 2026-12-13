#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 3 ]]; then
    printf 'Usage: %s CONTROL_3.1.1_SRPM CHECKED_ADRENO_ELF_REQUIRES OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
repo=$(git -C "$packaging" rev-parse --show-toplevel)
previous=$(realpath -e -- "$1")
adreno_deps=$(realpath -e -- "$2")
output=$(realpath -m -- "$3")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]

previous_hash=1df2d2988c61fe1be9906ce9b52ac0642464c567edf0137e71bacaab01357237
adreno_deps_hash=390137918018494ca2cc509b0555199f472b9cc7c5536c6ac1c635400cb8fcc9
rust_hash=1e1ad91fd73af29aa2cc37e20d917a294826447dfb7caa33349a0fe99b821131
configuration=a9392c2887f74c3727bbb092464c597ab06e8cc8
adreno_plugin=bd1834ac2d9575d042b6dd93a80d8d6d353f0076
adreno_sampling=d0ed55259c31eb3ef0b6b76fbd3256d0a462b9ca

work=$(mktemp -d)
packed=
trap 'find "$work" -depth -delete; if [[ -n $packed ]]; then unlink "$packed"; fi' EXIT
mkdir -p "$work"/{SOURCES,SPECS,SRPMS,archive}

printf '%s  %s\n%s  %s\n' "$previous_hash" "$previous" "$adreno_deps_hash" "$adreno_deps" | sha256sum -c --strict
rpm2cpio "$previous" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
archive=$work/SOURCES/ukectl-rust-startup.tar.xz
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$rust_hash" "$archive" | sha256sum -c --strict --quiet
tar -xJf "$archive" -C "$work/archive"

crate=$work/archive/ukectl
git -C "$repo" archive "$configuration:components/uke-control/ukectl" \
    src/install_profile/configuration.rs src/install_profile/stored.rs | tar -xf - -C "$crate"
for manifest in "$crate/Cargo.toml" "$crate/tools/speaker-runtime/Cargo.toml" "$crate/tools/fastrpc-integration/Cargo.toml"; do
    test "$(grep -Fxc 'version = "3.1.1"' "$manifest")" = 1
    sed -i 's/^version = "3\.1\.1"$/version = "3.1.2"/' "$manifest"
done
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
read -r next_rust_hash _ < <(sha256sum "$archive")

adreno_archive=$work/SOURCES/uke-control-adreno-rust.tar.xz
adreno=$work/archive/adreno-rust
mkdir "$adreno"
git -C "$repo" archive "$adreno_plugin:components/uke-control/adreno-ksystemstats" | tar -xf - -C "$adreno"
git -C "$repo" show "$adreno_sampling:components/uke-control/ukectl/src/adreno_stats.rs" > "$adreno/adreno_stats.rs"
git -C "$repo" show "$adreno_plugin:components/uke-control/LICENSE" > "$adreno/LICENSE"
install -m644 "$adreno_deps" "$adreno/plugin-elf.requires"
(
    cd "$adreno"
    find . -type f -print0 | sort -z | xargs -0 sha256sum > "$work/adreno-sha256"
    mv "$work/adreno-sha256" SHA256SUMS
)
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$adreno_archive" -C "$work/archive" adreno-rust
read -r adreno_hash _ < <(sha256sum "$adreno_archive")

test "$(grep -Fxc '%global uke_control_version 3.1.1' "$spec")" = 1
test "$(grep -Fc "$rust_hash" "$spec")" = 1
test "$(grep -Fxc 'Source146: pogo-desktop-rust-payload.patch' "$spec")" = 1
test "$(grep -Fxc '%changelog' "$spec")" = 1
test "$(grep -Fc '/check-adaptive-plugin-deps.sh' "$spec")" = 2
test "$(grep -Fc 'DESTDIR=%{buildroot} cmake --install "$adaptive/redhat-linux-build"' "$spec")" = 1

awk -v dependencies="$adreno_deps" -v adreno_hash="$adreno_hash" '
    /^Requires: \(ld-linux-aarch64[.]so[.]1\(\)\(64bit\) if ksystemstats\)$/ {
        while ((getline dependency < dependencies) > 0)
            print "Requires: (" dependency " if ksystemstats)"
        close(dependencies)
        optional = 1
    }
    /^Source56: / { optional = 0 }
    optional { next }
    /^Source146: / {
        print
        print "Source147: uke-control-adreno-rust.tar.xz"
        next
    }
    /prepare-adaptive-sources[.]sh / {
        print
        print "printf '\''%%s  %%s\\n'\'' " adreno_hash " %{SOURCE147} | sha256sum -c --strict --quiet -"
        print "tar -xJf %{SOURCE147} -C %{_builddir}/uke-control-adaptive"
        print "(cd %{_builddir}/uke-control-adaptive/adreno-rust; sha256sum -c --strict --quiet SHA256SUMS)"
        print "jq -R -s '\''{plugin_elf_requires: (split(\"\\n\") | map(select(length > 0)))}'\'' %{_builddir}/uke-control-adaptive/adreno-rust/plugin-elf.requires > %{_builddir}/uke-control-adaptive/adreno-plugin-deps.json"
        next
    }
    /^cmake --build redhat-linux-build -j"\$RPM_BUILD_NCPUS" --verbose$/ {
        print
        print "adreno=%{_builddir}/uke-control-adaptive/adreno-rust"
        print "cmake -S \"$adreno\" -B \"$adreno/build\" -G Ninja -DCMAKE_INSTALL_PREFIX:PATH=/usr -DCMAKE_INSTALL_DO_STRIP:BOOL=OFF -DLIB_INSTALL_DIR:PATH=/usr/lib64 -DUKE_ADRENO_STATS_SOURCE=\"$adreno/adreno_stats.rs\" -DBUILD_TESTING=ON"
        print "cmake --build \"$adreno/build\" -j\"$RPM_BUILD_NCPUS\" --verbose"
        next
    }
    /redhat-linux-build\/libuke_adreno\.so.*adaptive-services\.json/ {
        print " \"$adreno/build/libuke_adreno.so\" %{_builddir}/uke-control-adaptive/adreno-plugin-deps.json \\"
        next
    }
    /^DESTDIR=%\{buildroot\} cmake --install "\$adaptive\/redhat-linux-build"$/ {
        print "DESTDIR=%{buildroot} cmake --install %{_builddir}/uke-control-adaptive/adreno-rust/build"
        next
    }
    /^ctest --test-dir "\$adaptive\/redhat-linux-build"/ {
        print
        print "ctest --test-dir %{_builddir}/uke-control-adaptive/adreno-rust/build --output-on-failure -j\"$RPM_BUILD_NCPUS\""
        print "test ! -e %{buildroot}%{_libdir}/qt6/plugins/ksystemstats/libuke_adreno_fixture.so"
        print "printf '\''Rust Adreno plugin passed its KDE factory and sensor tests\\n'\''"
        next
    }
    /^ %\{_builddir\}\/uke-control-adaptive-overlay\/adaptive-services\.json \\$/ {
        print " %{_builddir}/uke-control-adaptive/adreno-plugin-deps.json \\"
        next
    }
    { print }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
sed -i -e 's/^%global uke_control_version 3\.1\.1$/%global uke_control_version 3.1.2/' \
    -e "s/$rust_hash/$next_rust_hash/" \
    -e '/^%changelog$/a\* Mon Nov 30 2026 Uke Linux Maintainers - 3.1.2-1\n- Release configuration file locks after each repair and run Adreno sampling in Rust.\n' \
    "$spec"
test "$(grep -Fc 'adreno-plugin-deps.json' "$spec")" = 3
test "$(grep -Fc 'adreno-rust/build' "$spec")" = 2

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.1.2-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
