#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C
umask 077

if [[ $# != 4 ]]; then
    printf 'Usage: %s CORE-SPEC SHADER-SRPM RPM-KEY-DB NEW-OUTPUT\n' "$0" >&2
    exit 2
fi
parent=$(realpath -e "$1")
shader=$(realpath -e "$2")
keydb=$(realpath -e "$3")
output=$(realpath -m "$4")
[[ ! -e $output && ! -L $output ]]
printf '%s  %s\n' 4f92d93596b416780d293736e36f1670a4febab19fdf05d8390c69f680fe9f5f "$shader" |
    sha256sum --check --strict
rpmkeys --dbpath "$keydb" --checksig "$shader"

tarball=uke-shader-cache-1.6.0.tar.gz
spec=$output/uke-control.spec
mkdir "$output"
rpm2cpio "$shader" | cpio -i --quiet --to-stdout "./$tarball" > "$output/$tarball"
printf '%s  %s\n' 00b07b9a29a7eef15e3a3fa1a6d0c05295e570d8d187f96c548e1dcfc943fc21 "$output/$tarball" |
    sha256sum --check --strict
install -m644 "$parent" "$spec"
if grep -Eq '^Source230:|Provides:.*uke-shader-cache' "$spec"; then exit 1; fi
[[ $(grep -Ec '^%files( -f .*media-runtime/rpm-files)?$' "$spec") == 1 ]]
sed -i '/^Source400:/a Source230: uke-shader-cache-1.6.0.tar.gz\nRequires: /usr/bin/mkdir /usr/bin/cat /usr/bin/flock /usr/bin/ln /usr/bin/mktemp /usr/bin/rm /usr/bin/rpm /usr/bin/sha256sum /usr/bin/sort\nProvides: uke-shader-cache = 1.6.0-1%{?dist}\nObsoletes: uke-shader-cache <= 1.6.0-1%{?dist}' "$spec"
sed -i '/^%prep$/r /dev/stdin' "$spec" <<'PREP'
printf '%%s  %%s\n' 00b07b9a29a7eef15e3a3fa1a6d0c05295e570d8d187f96c548e1dcfc943fc21 %{SOURCE230} | sha256sum --check --strict
tar -xzf %{SOURCE230} -C %{_builddir}
PREP
sed -i '/^%install$/r /dev/stdin' "$spec" <<'INSTALL'
cache=%{_builddir}/uke-shader-cache-1.6.0
install -Dpm755 "$cache/src/uke-shader-cache" %{buildroot}%{_bindir}/uke-shader-cache
install -Dpm644 "$cache/LICENSE" %{buildroot}%{_licensedir}/uke-shader-cache/LICENSE
install -Dpm644 "$cache/docs/SHADER-CACHE.md" %{buildroot}%{_docdir}/uke-shader-cache/SHADER-CACHE.md
INSTALL
sed -i '/^%check$/r /dev/stdin' "$spec" <<'CHECK'
cache=%{_builddir}/uke-shader-cache-1.6.0
cmp "$cache/src/uke-shader-cache" %{buildroot}%{_bindir}/uke-shader-cache
bash "$cache/tests/shader-cache.sh" %{buildroot}%{_bindir}/uke-shader-cache
test "$(bash %{buildroot}%{_bindir}/uke-shader-cache --version)" = 'uke-shader-cache 1.6.0'
CHECK
sed -i '/^%files\( -f .*media-runtime\/rpm-files\)\?$/a %{_bindir}/uke-shader-cache\n%license %{_licensedir}/uke-shader-cache/LICENSE\n%doc %{_docdir}/uke-shader-cache/SHADER-CACHE.md' "$spec"
rpmspec --target aarch64 --define 'dist .fc46' -q --provides "$spec" | grep -Fx 'uke-shader-cache = 1.6.0-1.fc46'
