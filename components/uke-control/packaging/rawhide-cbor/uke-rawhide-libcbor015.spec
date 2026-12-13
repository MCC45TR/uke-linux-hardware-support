%global debug_package %{nil}
%global _build_id_links none
# Preserve the original, signed Fedora ELF payload byte for byte.
%global __os_install_post %{nil}
%global compatdir %{_libdir}/uke-rawhide-libcbor015

Name:           uke-rawhide-libcbor015
Version:        0.15.0
Release:        1%{?dist}
Summary:        Fedora libcbor 0.15 compatibility ABI for Uke Rawhide
License:        MIT
URL:            https://packages.fedoraproject.org/pkgs/libcbor/libcbor/
Source0:        https://kojipkgs.fedoraproject.org/packages/libcbor/%{version}/1.fc46/data/signed/91211fce/aarch64/libcbor-%{version}-1.fc46.aarch64.rpm
ExclusiveArch:  aarch64
BuildRequires:  binutils cpio fedora-gpg-keys glibc-common rpm-build
Requires:       glibc-common

%description
The original Fedora libcbor 0.15 shared library in a compatibility directory.
This allows Rawhide quic-teec to use ABI 0.15 while packages such as libfido2
continue using the distribution's installed libcbor 0.14. The standard library
directory takes precedence once Fedora publishes that ABI in the compose.

%prep
%setup -q -T -c
echo "69024d597d373fba9ecee8115299f7503340276374aa2bf4e616f35401efe194  %{SOURCE0}" | sha256sum --check --strict
mkdir trust
rpmkeys --dbpath "$PWD/trust" --import /usr/share/pki/rpm-gpg/RPM-GPG-KEY-fedora-46-primary
rpmkeys --dbpath "$PWD/trust" --checksig -v %{SOURCE0} > signature.txt
grep -F 'key fingerprint: d924b10d3e810dabdd8b56b596e7e91491211fce: OK' signature.txt
rpm2cpio %{SOURCE0} | cpio -idm --quiet --no-absolute-filenames --no-preserve-owner \
    ./usr/lib64/libcbor.so.0.15.0 ./usr/share/licenses/libcbor/LICENSE.md

%install
install -Dm755 usr/lib64/libcbor.so.0.15.0 %{buildroot}%{compatdir}/libcbor.so.0.15.0
ln -s libcbor.so.0.15.0 %{buildroot}%{compatdir}/libcbor.so.0.15
install -d %{buildroot}%{_sysconfdir}/ld.so.conf.d
printf '%%s\n' %{_libdir} %{compatdir} > %{buildroot}%{_sysconfdir}/ld.so.conf.d/zz-uke-rawhide-libcbor015.conf

%check
installed=%{buildroot}%{compatdir}/libcbor.so.0.15.0
cmp usr/lib64/libcbor.so.0.15.0 "$installed"
readelf -h "$installed" | grep 'Machine:.*AArch64'
readelf -d "$installed" | grep 'SONAME.*\[libcbor.so.0.15\]'
test "$(readlink %{buildroot}%{compatdir}/libcbor.so.0.15)" = libcbor.so.0.15.0
mkdir -p "$PWD/distribution"
cp -- "$installed" "$PWD/distribution/"
sed -e "s|^%{_libdir}$|$PWD/distribution|" -e "s|^%{compatdir}$|%{buildroot}%{compatdir}|" \
    %{buildroot}%{_sysconfdir}/ld.so.conf.d/zz-uke-rawhide-libcbor015.conf > verify.conf
ldconfig -C "$PWD/compat.cache" -f "$PWD/verify.conf" -X -i
ldconfig -p -C "$PWD/compat.cache" | awk -v distribution="$PWD/distribution/libcbor.so.0.15" \
    -v compat="%{buildroot}%{compatdir}/libcbor.so.0.15" '
        $1 == "libcbor.so.0.15" { count++; if (count == 1 && $NF == distribution) preferred = 1; if ($NF == compat) fallback = 1 }
        END { exit !(preferred && fallback) }'

%files
%license usr/share/licenses/libcbor/LICENSE.md
%dir %{compatdir}
%{compatdir}/libcbor.so.0.15
%{compatdir}/libcbor.so.0.15.0
%{_sysconfdir}/ld.so.conf.d/zz-uke-rawhide-libcbor015.conf

%changelog
* Sun Nov 29 2026 Uke Linux - 0.15.0-1
- Supply the original Fedora libcbor 0.15 ABI alongside libcbor 0.14.
