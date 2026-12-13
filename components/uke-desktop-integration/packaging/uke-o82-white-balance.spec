Name: uke-o82-white-balance
Version: 0.3.0
Release: 2%{?dist}
Summary: Calibrate and adapt the Uke O82 panel white
License: MIT
URL: https://github.com/MCC45TR/uke-linux-hardware-support
Source0: %{name}-%{version}.tar.xz
ExclusiveArch: aarch64
BuildRequires: gcc-c++ pkgconf-pkg-config desktop-file-utils
BuildRequires: pkgconfig(Qt6Widgets) >= 6.12
BuildRequires: pkgconfig(Qt6DBus) pkgconfig(lcms2)
Requires: /usr/bin/kscreen-doctor
Requires: uke-control >= 2.17.0-62
Requires: qt6-qtwayland

%description
A native desktop tool for adjusting the O82 panel white against a visual
reference. Export per-channel white balance curves to a private ICC profile.
Adapt the display white to ambient light while the desktop session is active.

%prep
%autosetup

%build
g++ -std=c++20 %{optflags} -Wall -Wextra -Werror \
    main.cpp profile.cpp ambient.cpp $(pkg-config --cflags --libs Qt6Widgets Qt6DBus lcms2) \
    %{build_ldflags} -o uke-o82-white-balance

%install
install -Dpm755 uke-o82-white-balance %{buildroot}%{_bindir}/uke-o82-white-balance
desktop-file-install --dir=%{buildroot}%{_datadir}/applications org.uke.O82WhiteBalance.desktop

%check
./uke-o82-white-balance --self-test
desktop-file-validate org.uke.O82WhiteBalance.desktop

%files
%license LICENSE
%doc README.md
%{_bindir}/uke-o82-white-balance
%{_datadir}/applications/org.uke.O82WhiteBalance.desktop

%changelog
* Sun Nov 22 2026 Uke contributors - 0.3.0-2
- Reject repeated sensor timestamps and verify restoration of the sRGB selection.

* Sun Nov 22 2026 Uke contributors - 0.3.0-1
- Adapt the calibrated white point using the Uke front color sensor.

* Sun Nov 22 2026 Uke contributors - 0.2.0-2
- Verify delayed KScreen state and recover incomplete preview selection.

* Sun Nov 22 2026 Uke contributors - 0.2.0-1
- Preview and save white balance on top of the fitted factory ICC transform.

* Sun Nov 22 2026 Uke contributors - 0.1.0-2
- Add a native O82 white balance preview and per-channel ICC export.
