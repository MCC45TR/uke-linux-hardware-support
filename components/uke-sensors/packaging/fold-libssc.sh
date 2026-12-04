#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C
umask 077

if [[ $# != 4 ]]; then
    printf 'Usage: %s PROXY-SRPM LEGACY-RPM-DIRECTORY RPM-KEY-DB NEW-OUTPUT\n' "$0" >&2
    exit 2
fi
parent=$(realpath -e "$1")
inputs=$(realpath -e "$2")
keydb=$(realpath -e "$3")
output=$(realpath -m "$4")
[[ ! -e $output && ! -L $output ]]
mkdir "$output"
devel=uke-libssc-devel-0.4.4-26.fc46.aarch64.rpm
source=uke-libssc-0.4.4-26.fc46.src.rpm
printf '%s  %s\n' f72124fd7ad56252c476bb972207f746df1cffc565bab2fadde5b645cac56b32 "$parent" \
    9e33e9169feed57f7d227d4535dd73cc327ff407bae2b54218231f93a159270d "$inputs/$devel" \
    f5261eff04181e573830be67280f15fae5fe25814020225b409efe5575d39f73 "$inputs/$source" |
    sha256sum --check --strict
rpmkeys --dbpath "$keydb" --checksig "$parent" "$inputs/$devel" "$inputs/$source"
rpm2cpio "$parent" | cpio -t --quiet |
    awk '{sub(/^\.\//,""); if ($0 !~ /^[A-Za-z0-9_+.-]+$/ || $0 ~ /^\.+$/ || seen[$0]++) exit 1}'
rpm2cpio "$parent" | (cd "$output"; cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
install -m644 "$inputs/$devel" "$inputs/$source" "$output/"
(cd "$output"; sha256sum "$devel" "$source" >> signed-libssc.sha256)
spec=$output/uke-iio-sensor-proxy.spec
[[ $(grep -Fxc 'BuildRequires: gcc-c++ pkgconfig(libssc)' "$spec") == 1 ]]
sed -i '/^Source6:/a Source7: uke-libssc-devel-0.4.4-26.fc46.aarch64.rpm\nSource8: uke-libssc-0.4.4-26.fc46.src.rpm\n%global ssc_overlay %{_builddir}/uke-libssc-sdk' "$spec"
sed -i 's/^Release: 28%{?dist}$/Release: 30%{?dist}/;
    s/^BuildRequires: gcc-c++ pkgconfig(libssc)$/BuildRequires: gcc-c++ pkgconf-pkg-config pkgconfig(qmi-glib) protobuf-c/' "$spec"
sed -i '/^%setup -q$/r /dev/stdin' "$spec" <<'SDK'
rpmkeys --define "_dbpath $trust" --checksig %{SOURCE7} %{SOURCE8}
mkdir -p %{ssc_overlay}/pkgconfig
(cd %{ssc_overlay};
 for member in %{SOURCE1} %{SOURCE7}; do
    rpm2cpio "$member" | cpio -idm --quiet --no-absolute-filenames --no-preserve-owner
 done)
sed "s|^prefix=/usr$|prefix=%{ssc_overlay}/usr|" \
    %{ssc_overlay}/usr/lib64/pkgconfig/libssc.pc > %{ssc_overlay}/pkgconfig/libssc.pc
SDK
sed -i '/^%build$/a export PKG_CONFIG_PATH="%{ssc_overlay}/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"' "$spec"
sed -i '/^%install$/r /dev/stdin' "$spec" <<'INSTALL'
install -d %{buildroot}%{_includedir} %{buildroot}%{_libdir}/pkgconfig
cp -a %{ssc_overlay}/usr/include/libssc %{buildroot}%{_includedir}/
cp -a %{ssc_overlay}/usr/lib64/libssc.so %{buildroot}%{_libdir}/
install -m644 %{ssc_overlay}/usr/lib64/pkgconfig/libssc.pc %{buildroot}%{_libdir}/pkgconfig/
INSTALL
sed -i '/^%check$/r /dev/stdin' "$spec" <<'CHECK'
export LD_LIBRARY_PATH="%{ssc_overlay}/usr/lib64${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
readelf -d %{buildroot}%{_libexecdir}/iio-sensor-proxy | grep -F 'libssc.so.2'
diff -r %{ssc_overlay}/usr/include/libssc %{buildroot}%{_includedir}/libssc
cmp %{ssc_overlay}/usr/lib64/pkgconfig/libssc.pc %{buildroot}%{_libdir}/pkgconfig/libssc.pc
test "$(readlink %{buildroot}%{_libdir}/libssc.so)" = "$(readlink %{ssc_overlay}/usr/lib64/libssc.so)"
CHECK
sed -i '/^%description -n uke-iio-sensor-proxy-docs$/,/^%prep$/{ /^%prep$/e cat /dev/stdin
}' "$spec" <<'PACKAGE'
%package -n uke-libssc-devel
Version: 0.4.4
Release: 27%{?dist}
Summary: Development files for the Uke Qualcomm Sensor Core library
License: GPL-3.0-or-later
Requires: uke-iio-sensor-proxy%{?_isa} = 3.9-30%{?dist}
Provides: libssc-devel = 0.4.4-27%{?dist}
Provides: libssc-devel%{?_isa} = 0.4.4-27%{?dist}
Obsoletes: libssc-devel < 0.4.4-27%{?dist}

%description -n uke-libssc-devel
Headers, build metadata and the linker name for the Uke Sensor Core library.

PACKAGE
sed -i '/^%changelog$/e cat /dev/stdin' "$spec" <<'FILES'
%files -n uke-libssc-devel
%{_includedir}/libssc/
%{_libdir}/libssc.so
%{_libdir}/pkgconfig/libssc.pc

FILES
sed -i '/^%changelog$/a * Fri Dec 04 2026 Uke Maintainers - 3.9-30\n- Build and publish the retained Sensor Core SDK with the sensor proxy.\n' "$spec"
rpmspec --target aarch64 --define 'dist .fc46' -q --qf '%{NAME} %{VERSION}-%{RELEASE}\n' "$spec"
