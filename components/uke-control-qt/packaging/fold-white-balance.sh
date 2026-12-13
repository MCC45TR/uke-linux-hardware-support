#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C
umask 077

if [[ $# != 3 ]]; then
    printf 'Usage: %s QT-SRPM WHITE-BALANCE-SRPM NEW-SOURCE-DIRECTORY\n' "$0" >&2
    exit 2
fi
output=$(realpath -m -- "$3")
[[ ! -e $output && ! -L $output ]]
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
mkdir "$work/qt" "$work/white"
extract() {
    local rpm=$1 expected=$2 directory=$3
    printf '%s  %s\n' "$expected" "$rpm" | sha256sum -c --strict --quiet
    rpm2cpio "$rpm" | cpio -t --quiet |
        awk '{ sub(/^\.\//, ""); if ($0 !~ /^[A-Za-z0-9_.+-]+$/ || seen[$0]++) exit 1 }'
    rpm2cpio "$rpm" | (cd "$directory"; cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
}
extract "$1" 47da18267f4049bbaf81992030298a0a4e3bf2896f35963cb03adf3c768bfa0a "$work/qt"
extract "$2" 5956607a82540e4ed3747160ff83ea1308d4a1d61837f6d0c4c7df6bf0a8e6e8 "$work/white"

old=1.23.1
version=1.24.0
qt=uke-control-qt
tar -xzf "$work/qt/$qt-$old.tar.gz" -C "$work"
mv "$work/$qt-$old" "$work/$qt-$version"
source=$work/$qt-$version
for path in CMakeLists.txt native/Cargo.toml qt-model/Cargo.toml; do
    test "$(grep -Fc "$old" "$source/$path")" = 1
    sed -i 's/1\.23\.1/1.24.0/' "$source/$path"
done
feed=$source/changelog/index.json
jq '.entries |= ([{version:"Uke Control Qt 1.24.0", date:"2026-12-03", summary:"O82 white balance", changes:["The O82 white-balance tool ships with Uke Control Qt."]}] + .)' "$feed" > "$feed.new"
mv "$feed.new" "$feed"

spec=$work/qt/uke-control-qt.spec
test "$(grep -Fc 'Version:        1.23.1' "$spec")" = 1
sed -i -e 's/^Version:        1\.23\.1$/Version:        1.24.0/' \
    -e '/^Source4:/a Source5:        uke-o82-white-balance-0.3.0.tar.xz\nBuildRequires:  pkgconfig(Qt6Widgets) >= 6.12\nBuildRequires:  pkgconfig(Qt6DBus) pkgconfig(lcms2)\nRequires:       /usr/bin/kscreen-doctor qt6-qtwayland\nProvides:       uke-o82-white-balance = 0.3.0-2%{?dist}\nProvides:       uke-o82-white-balance%{?_isa} = 0.3.0-2%{?dist}\nObsoletes:      uke-o82-white-balance <= 0.3.0-2%{?dist}' \
    -e '/^%autosetup /a printf "%%s  %%s\\n" 391dc108d3e1117f51c74878dfd46e734358c50c9ca8056efa60c8f1241bfdff "%{SOURCE5}" | sha256sum -c --strict --quiet\ntar -xJf "%{SOURCE5}"' \
    -e '/^%cmake_build$/a (\ncd uke-o82-white-balance-0.3.0\ng++ -std=c++20 %{optflags} -Wall -Wextra -Werror main.cpp profile.cpp ambient.cpp $(pkg-config --cflags --libs Qt6Widgets Qt6DBus lcms2) %{build_ldflags} -o uke-o82-white-balance\n)' \
    -e '/^%cmake_install$/a (\ncd uke-o82-white-balance-0.3.0\ninstall -Dpm755 uke-o82-white-balance %{buildroot}%{_bindir}/uke-o82-white-balance\ndesktop-file-install --dir=%{buildroot}%{_datadir}/applications org.uke.O82WhiteBalance.desktop\ninstall -Dpm644 LICENSE %{buildroot}%{_licensedir}/uke-o82-white-balance/LICENSE\ninstall -Dpm644 README.md %{buildroot}%{_docdir}/uke-o82-white-balance/README.md\n)' \
    -e '/^%check$/a %{buildroot}%{_bindir}/uke-o82-white-balance --self-test\ndesktop-file-validate %{buildroot}%{_datadir}/applications/org.uke.O82WhiteBalance.desktop' \
    -e '/^%files$/a %{_bindir}/uke-o82-white-balance\n%{_datadir}/applications/org.uke.O82WhiteBalance.desktop\n%license %{_licensedir}/uke-o82-white-balance/\n%doc %{_docdir}/uke-o82-white-balance/' \
    -e '/^%changelog$/a * Thu Dec 03 2026 Uke Linux Maintainers - 1.24.0-1\n- Consolidate the existing O82 white-balance application and its tests.\n' "$spec"
install -m644 "$spec" "$source/packaging/uke-control-qt.spec"
install -m644 "$work/white/uke-o82-white-balance-0.3.0.tar.xz" "$work/qt/"
tar --sort=name --mtime=@1796256000 --owner=0 --group=0 --numeric-owner \
    -czf "$work/qt/$qt-$version.tar.gz" -C "$work" "$qt-$version"
unlink "$work/qt/$qt-$old.tar.gz"
test "$(rpmspec --target aarch64 --define 'dist .fc46' -q --qf '%{NAME}-%{VERSION}-%{RELEASE}' "$spec")" = uke-control-gui-qt-1.24.0-1.fc46
mv -T -- "$work/qt" "$output"
