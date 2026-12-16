%global source_name uke-control-gtk
Name: uke-control-gui-gtk
Version: 1.1.0
Release: 1%{?dist}
Summary: Native GTK frontend for Uke device controls
License: MIT
URL: https://github.com/MCC45TR/uke-linux-hardware-support
Source0: %{source_name}-%{version}.tar.gz
Source1: uke-control-client-source.tar.gz
Provides: uke-control-gtk = %{version}-%{release}
Obsoletes: uke-control-gtk < 1.0.0-3
BuildRequires: gcc-c++ cmake
BuildRequires: pkgconfig(gtk4) >= 4.12
BuildRequires: pkgconfig(libadwaita-1) >= 1.5
BuildRequires: pkgconfig(jsoncpp) binutils
BuildRequires: desktop-file-utils
BuildRequires: pam-devel
Requires: polkit
Requires: uke-control >= 2.8.1-7
Requires: uke-control(frontend-v1) >= 1
Requires: %{_libexecdir}/uke-control/frontend-request
Requires: gnome-terminal

%description
Native C++ GTK 4 and libadwaita application for Uke observations and guarded
control requests. Includes task navigation, typed forms, asynchronous reads,
explicit request review and simulation. Standard requests continue in a distribution
terminal through the original Uke Control backend.

%prep
%autosetup -n %{source_name}-%{version} -a 1

%build
%cmake -DBUILD_TESTING=ON -DUKE_CONTROL_SOURCE="$PWD/.control-sdk" -DUKE_CONTROL_STATIC_CLIENT=ON
%cmake_build

%install
%cmake_install
desktop-file-validate %{buildroot}%{_datadir}/applications/org.uke.Control.Gtk.desktop

%check
%ctest
readelf -d %{buildroot}%{_bindir}/uke-control-gtk > client-linkage.txt
! grep -F 'libuke-control-client.so' client-linkage.txt
for action in first-setup decrypt encrypt; do
  if env -u PKEXEC_UID %{buildroot}%{_libexecdir}/uke-control-gtk/root-encryption "$action" </dev/null; then exit 1; fi
done
test -s %{buildroot}%{_prefix}/lib/pam.d/uke-gtk-root-encryption
grep -F '>%{_libexecdir}/uke-control-gtk/root-encryption<' %{buildroot}%{_datadir}/polkit-1/actions/org.senemos.uke.gtk-root-encryption.policy

%files
%license LICENSE
%doc README.md
%{_bindir}/uke-control-gtk
%{_libexecdir}/uke-control-gtk/root-encryption
%{_prefix}/lib/pam.d/uke-gtk-root-encryption
%{_datadir}/polkit-1/actions/org.senemos.uke.gtk-root-encryption.policy
%{_datadir}/applications/org.uke.Control.Gtk.desktop
%{_datadir}/icons/hicolor/scalable/apps/org.uke.Control.Gtk.svg

%changelog
* Wed Dec 16 2026 Uke Linux Maintainers - 1.1.0-1
- Offer optional Linux root encryption on compatible devices through the signed kernel.

* Sun Nov 29 2026 Uke Linux Maintainers - 1.0.1-1
- Link the GUI client adapter into the application for compatibility with the unified Rust backend.

* Tue Nov 03 2026 Uke contributors - 1.0.0-3
- Publish the GTK GUI under its canonical name with matched backend requirements.

* Mon Nov 02 2026 Uke contributors - 1.0.0-2
- Prepare the independent source build and retain native fixture checks.
