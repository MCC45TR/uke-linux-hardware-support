Name:           uke-stage
Version:        1.2.0
Release:        1%{?dist}
Summary:        Window groups and live previews for Plasma Wayland
License:        MIT
URL:            https://github.com/MCC45TR/uke-linux-hardware-support
Source0:        %{name}-%{version}.tar.gz
ExclusiveArch:  x86_64 aarch64

BuildRequires:  cmake
BuildRequires:  gcc-c++
BuildRequires:  rust
BuildRequires:  rust-std-static
BuildRequires:  cmake(Qt6Qml)
BuildRequires:  cmake(Qt6Widgets)
BuildRequires:  cmake(Qt6DBus)
BuildRequires:  cmake(KF6Config) >= 6.33
BuildRequires:  qt6-qtdeclarative-devel
BuildRequires:  desktop-file-utils
Requires:       kwin >= 6.8
Requires:       kf6-kcmutils
Requires:       kf6-kirigami
Requires:       qt6-qtdeclarative

%description
Uke Stage groups windows on each Plasma desktop and display. A KWin
effect draws live previews, a companion effect animates switches, and
a Qt application controls the behavior.

%prep
%autosetup

%build
%cmake -DBUILD_TESTING=ON
%cmake_build

%install
%cmake_install

%check
%ctest
desktop-file-validate src/org.uke.stage.desktop
QT_QPA_PLATFORM=offscreen %{buildroot}%{_bindir}/uke-stage --version | grep -Fx 'uke-stage %{version}'
for f in stage/contents/ui/*.qml; do
    %{_libdir}/qt6/libexec/qmlcachegen -o "%{_vpath_builddir}/$(basename "$f")c" "$f"
done

%files
%license LICENSE
%doc README.md
%{_bindir}/uke-stage
%{_datadir}/applications/org.uke.stage.desktop
%{_libdir}/qt6/qml/org/uke
%{_datadir}/kwin/effects/ukestage
%{_datadir}/kwin/effects/ukestageflow

%changelog
* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 1.2.0-1
- Present Uke Stage as a KWin desktop effect with flat or angled live previews.
- Add a button to join and arrange windows side by side.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 1.1.0-1
- Leave shortcuts unassigned and add preview sizing and group controls.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 1.0.1-1
- Notify KWin when changing the active minimize effect.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 1.0.0-1
- Add desktop and display window groups, previews, settings and a minimize effect.
