Name: uke-keep-windows-inside
Version: 0.1.0
Release: 1%{?dist}
Summary: KWin script that fits windows after a screen rotation
License: GPL-2.0-or-later
URL: https://github.com/MCC45TR/uke-linux-hardware-support
Source0: %{name}-%{version}.tar.gz
BuildArch: noarch
Requires: kwin >= 6.8.0

%description
A KWin script for tablets. After the screen geometry changes it moves
normal windows into the work area and reduces those that are too large, and it
restores their earlier place when the screen is rotated back. It is enabled by
default, can be turned off in System Settings and replaces no KDE file.

%prep
%setup -q

%build

%install
install -Dm644 src/keep-windows-inside/metadata.json %{buildroot}%{_datadir}/kwin/scripts/keep-windows-inside/metadata.json
install -Dm644 src/keep-windows-inside/contents/code/main.js %{buildroot}%{_datadir}/kwin/scripts/keep-windows-inside/contents/code/main.js

%files
%license LICENSE.GPL-3.0
%doc docs/WINDOW-ROTATION.md
%{_datadir}/kwin/scripts/keep-windows-inside/

%changelog
* Tue Dec 01 2026 Shantil Khadatkar <89357370+Shantil-K@users.noreply.github.com> - 0.1.0-1
- Package a KWin script, enabled by default, that keeps windows inside a rotated screen.
