Name: openauto
Version: 1.1.1^20241212gitaa90412
Release: 2%{?dist}
Summary: Foreground Android Auto head unit for the local desktop
License: GPL-3.0-or-later
URL: https://github.com/f1xpl/openauto
# Repacked pinned sources without the upstream sample identity, see prepare.
Source0: %{name}-%{version}.tar.gz
ExclusiveArch: aarch64
Provides: bundled(aasdk) = 2.1^20180717git046b3b3
BuildRequires: gcc-c++ cmake make boost-devel openssl-devel openssl
BuildRequires: protobuf-compiler protobuf-devel libusb1-devel rtaudio-devel
BuildRequires: qt6-qtbase-devel qt6-qtconnectivity-devel qt6-qtmultimedia-devel
BuildRequires: systemd-rpm-macros binutils
Requires: qt6-qtmultimedia qt6-qtwayland gstreamer1-plugins-good
Requires: gstreamer1-plugins-bad-free
%global _lto_cflags %{nil}
%global _smp_build_ncpus 3

%description
Android Auto projection for a local desktop with an authorized head unit
identity. The application runs on demand. It includes the AASDK protocol
implementation and uses Fedora's crypto policy.

%prep
%autosetup
bash port
if grep -rqE -- 'BEGIN (RSA |EC |)PRIVATE KEY|SSL_VERIFY_NONE' aasdk/src; then exit 1; fi
%build
%cmake
%cmake_build
%install
%cmake_install
install -Dm644 70-openauto.rules %{buildroot}%{_udevrulesdir}/70-openauto.rules
%check
bash test %{buildroot}%{_bindir}/autoapp
if readelf -d %{buildroot}%{_bindir}/autoapp | grep -F libQt5; then exit 1; fi
readelf -d %{buildroot}%{_bindir}/autoapp | grep -F libQt6Multimedia
readelf -h %{buildroot}%{_bindir}/autoapp | grep AArch64
readelf -d %{buildroot}%{_bindir}/autoapp > linkage
if grep -E 'RPATH|RUNPATH|libpython' linkage; then exit 1; fi
if grep -aE -- 'BEGIN (RSA |EC |)PRIVATE KEY' %{buildroot}%{_bindir}/autoapp; then exit 1; fi

%files
%license COPYING
%doc README.md
%{_bindir}/autoapp
%{_udevrulesdir}/70-openauto.rules

%changelog
* Sun Dec 27 2026 Uke Linux Maintainers - 1.1.1^20241212gitaa90412-2
- Use Fedora Qt 6 audio, video and Bluetooth with desktop pairing confirmation.

* Sun Dec 27 2026 Uke Linux Maintainers - 1.1.1^20241212gitaa90412-1
- Build OpenAuto and its private AASDK implementation on Fedora.
- Require a local identity and limit USB access to the active seat.
