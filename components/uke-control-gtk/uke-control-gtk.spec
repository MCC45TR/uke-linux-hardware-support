%global source_name uke-control-gtk
Name: uke-control-gui-gtk
Version: 1.6.0
Release: 1%{?dist}
Summary: Native GTK frontend for Uke device controls
License: MIT
URL: https://github.com/MCC45TR/uke-linux-hardware-support
Source0: %{source_name}-%{version}.tar.gz
Source1: uke-control-client-source.tar.gz
Source2: action-catalog.json
Provides: uke-control-gtk = %{version}-%{release}
Obsoletes: uke-control-gtk < 1.0.0-3
BuildRequires: gcc-c++ cmake
BuildRequires: pkgconfig(gtk4) >= 4.12
BuildRequires: pkgconfig(libadwaita-1) >= 1.5
BuildRequires: pkgconfig(jsoncpp) binutils
BuildRequires: desktop-file-utils
BuildRequires: pam-devel
BuildRequires: cargo-rpm-macros crate(libc/default) crate(regex/default) crate(serde_json/default) crate(sha2/default) >= 0.11
BuildRequires: crate(libadwaita/default) >= 0.9.2 crate(libadwaita/v1_5) >= 0.9.2
BuildRequires: pkgconfig(libsystemd) xz
BuildRequires: systemd-rpm-macros
BuildRequires: make
Requires: (gnome-terminal if gnome-shell)
Requires: pulseaudio-utils
Requires: (uke-waydroid-integration >= 0.1.0-8 if waydroid)
Requires: neard >= 0.14
Requires: uke-shader-cache >= 1.8.1
Requires: polkit
Requires: ukectl >= 3.82.3
Requires: uke-control(frontend-v1) >= 1
Requires: %{_libexecdir}/uke-control/frontend-request
Requires: (gnome-terminal or konsole)

%description
Native Rust and C++ GTK 4 and libadwaita application for Uke observations and guarded
control requests. Includes task navigation, typed forms, asynchronous reads,
explicit request review and simulation. Standard requests continue in a distribution
terminal through the original Uke Control backend.

%prep
%autosetup -n %{source_name}-%{version} -a 1
bash native/prepare
pushd native
%cargo_prep
popd
pushd ui
%cargo_prep
popd

%build
pushd native
%cargo_build
popd
pushd ui
export CARGO_PROFILE_RPM_OPT_LEVEL=1 CARGO_PROFILE_RPM_DEBUG=0 CARGO_BUILD_JOBS=2
%cargo_build
popd
%cmake -DBUILD_TESTING=ON -DUKE_CONTROL_SOURCE="$PWD/.control-sdk" -DUKE_CONTROL_CATALOG="%{SOURCE2}" -DUKE_GTK_UI="$PWD/ui/target/rpm/libuke_gtk_ui.a"
%cmake_build

%install
%cmake_install
for provider in live-floor application-status application-control display-white-balance local-inference frequency-status frequency-control resource-status resource-control kernel-information uke-kernel-status wet-touch-filter waydroid-installer; do
  install -Dm755 native/target/rpm/$provider %{buildroot}%{_libexecdir}/uke-control-gtk/$provider
done
install -Dm644 changelog/index.json %{buildroot}%{_datadir}/uke-control-gtk/changelog.json
install -Dm644 -t %{buildroot}%{_datadir}/polkit-1/actions data/org.senemos.uke.gtk-*.policy
install -Dm644 -t %{buildroot}%{_unitdir} data/uke-gtk-*.service
mkdir -p %{buildroot}%{_unitdir}/multi-user.target.wants
ln -s ../uke-gtk-usb-protection.service %{buildroot}%{_unitdir}/multi-user.target.wants/uke-gtk-usb-protection.service
ln -s ../uke-gtk-display-white-balance.service %{buildroot}%{_unitdir}/multi-user.target.wants/uke-gtk-display-white-balance.service
desktop-file-validate %{buildroot}%{_datadir}/applications/org.uke.Control.Gtk.desktop

%check
%ctest
pushd ui
export CARGO_PROFILE_RPM_OPT_LEVEL=1 CARGO_PROFILE_RPM_DEBUG=0 CARGO_BUILD_JOBS=2
%cargo_test
popd
pushd native
%cargo_test
popd
%{buildroot}%{_libexecdir}/uke-control-gtk/waydroid-installer --version | grep -Fx %{version}
rc=0
%{buildroot}%{_libexecdir}/uke-control-gtk/live-floor invalid || rc=$?
test "$rc" = 64
for p in %{buildroot}%{_datadir}/polkit-1/actions/org.senemos.uke.gtk-*.policy; do
  path=$(sed -n 's|.*exec.path">\([^<]*\)<.*|\1|p' "$p" | head -1)
  test -n "$path" && test -x "%{buildroot}$path" || exit 1
done
readelf -d %{buildroot}%{_bindir}/uke-control-gtk > client-linkage.txt
if grep -E "libuke-control-client[.]so|libQt[56]|libKF[56]" client-linkage.txt; then exit 1; fi
for action in first-setup decrypt encrypt; do
  if env -u PKEXEC_UID %{buildroot}%{_libexecdir}/uke-control-gtk/root-encryption "$action" </dev/null; then exit 1; fi
done
test -s %{buildroot}%{_prefix}/lib/pam.d/uke-gtk-root-encryption
grep -F '>%{_libexecdir}/uke-control-gtk/root-encryption<' %{buildroot}%{_datadir}/polkit-1/actions/org.senemos.uke.gtk-root-encryption.policy

%files
%license LICENSE
%doc README.md
%{_bindir}/uke-control-gtk
%{_libexecdir}/uke-control-gtk/
%{_datadir}/uke-control-gtk/
%{_unitdir}/uke-gtk-*.service
%{_unitdir}/multi-user.target.wants/uke-gtk-usb-protection.service
%{_unitdir}/multi-user.target.wants/uke-gtk-display-white-balance.service
%{_prefix}/lib/pam.d/uke-gtk-root-encryption
%{_datadir}/polkit-1/actions/org.senemos.uke.gtk-*.policy
%{_datadir}/applications/org.uke.Control.Gtk.desktop
%{_datadir}/icons/hicolor/scalable/apps/org.uke.Control.Gtk.svg

%changelog
* Wed Dec 16 2026 Uke Linux Maintainers - 1.6.0-1
- Offer a live refresh floor only when supported by the active display driver.

* Wed Dec 16 2026 Uke Linux Maintainers - 1.5.0-1
- Show keyboard attachment, Focus Pen battery and a two-handle charging range.
- Use ukectl for device commands and check for Qt linkage.

* Wed Dec 16 2026 Uke Linux Maintainers - 1.4.0-1
- Use Rust and libadwaita for tool discovery, release information and application details.

* Wed Dec 16 2026 Uke Linux Maintainers - 1.3.0-1
- Add application presets, display white balance, lighting rules and local inference.

* Wed Dec 16 2026 Uke Linux Maintainers - 1.2.0-1
- Use the complete backend action catalog, native settings and hardware monitoring.

* Wed Dec 16 2026 Uke Linux Maintainers - 1.1.0-1
- Offer optional Linux root encryption on compatible devices through the signed kernel.

* Sun Nov 29 2026 Uke Linux Maintainers - 1.0.1-1
- Link the GUI client adapter into the application for compatibility with the unified Rust backend.

* Tue Nov 03 2026 Uke contributors - 1.0.0-3
- Publish the GTK GUI under its canonical name with matched backend requirements.

* Mon Nov 02 2026 Uke contributors - 1.0.0-2
- Prepare the independent source build and retain native fixture checks.
