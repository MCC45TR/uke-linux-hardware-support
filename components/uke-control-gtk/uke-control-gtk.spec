%global source_name uke-control-gtk
%global uke_gtk_providers boot-selector-settings usb-protection root-encryption live-floor application-status application-control display-white-balance local-inference frequency-status frequency-control resource-status resource-control kernel-information uke-kernel-status wet-touch-filter waydroid-installer
%global provider_link_flags -Clink-arg=-fuse-ld=lld -Clink-arg=-Wl,-z,pack-relative-relocs,-O2
Name: uke-control-gui-gtk
Version: 2.2.3
Release: 1%{?dist}
Summary: Native GTK frontend for Uke device controls
License: MIT
URL: https://github.com/MCC45TR/uke-linux-hardware-support
Source0: %{source_name}-%{version}.tar.gz
Source1: uke-control-client-source.tar.gz
Source2: action-catalog.json
Provides: uke-control-gtk = %{version}-%{release}
Obsoletes: uke-control-gtk < 1.0.0-3
BuildRequires: pkgconfig(gtk4) >= 4.12
BuildRequires: pkgconfig(libadwaita-1) >= 1.5
BuildRequires: binutils
BuildRequires: lld
BuildRequires: desktop-file-utils
BuildRequires: pam-devel
BuildRequires: cargo-rpm-macros crate(libc/default) crate(regex/default) crate(serde_json/default) crate(sha2/default) >= 0.11
BuildRequires: crate(libadwaita/default) >= 0.9.2 crate(libadwaita/v1_5) >= 0.9.2
BuildRequires: pkgconfig(libsystemd)
BuildRequires: systemd-rpm-macros
BuildRequires: crate(serde/default) crate(serde_json/float_roundtrip) crate(serde_json/preserve_order)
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
Native Rust application using GTK 4 and libadwaita for Uke observations and guarded
control requests. Includes task navigation, typed forms, asynchronous reads,
explicit request review and simulation. Standard requests continue in a distribution
terminal through the original Uke Control backend.

%prep
%autosetup -n %{source_name}-%{version} -a 1
install -Dm644 %{SOURCE2} ui/ukectl/data/action-catalog.json
pushd native
%cargo_prep
popd
pushd ui
%cargo_prep
popd

%build
pushd native
# Fedora's Cargo macros set RUSTFLAGS. Extend them only for native helpers.
%global build_rustflags %{build_rustflags} %{provider_link_flags}
%cargo_build
%undefine build_rustflags
popd
pushd ui
export CARGO_PROFILE_RPM_OPT_LEVEL=1 CARGO_PROFILE_RPM_DEBUG=0 CARGO_BUILD_JOBS=2
%cargo_build
popd

%install
install -Dm755 ui/target/rpm/uke-control-gtk %{buildroot}%{_bindir}/uke-control-gtk
install -Dm755 -t %{buildroot}%{_libexecdir}/uke-control-gtk ui/target/rpm/{session-settings,read-ndef}
install -Dm644 data/uke-gtk-root-encryption %{buildroot}%{_prefix}/lib/pam.d/uke-gtk-root-encryption
install -Dm644 -t %{buildroot}%{_datadir}/applications data/org.uke.Control.Gtk.desktop
install -Dm644 -t %{buildroot}%{_datadir}/icons/hicolor/scalable/apps data/org.uke.Control.Gtk.svg
for provider in %{uke_gtk_providers}; do
  install -Dm755 native/target/rpm/$provider %{buildroot}%{_libexecdir}/uke-control-gtk/$provider
done
install -Dm644 data/changelog.json %{buildroot}%{_datadir}/uke-control-gtk/changelog.json
install -Dm644 -t %{buildroot}%{_datadir}/polkit-1/actions data/org.senemos.uke.gtk-*.policy
install -Dm644 -t %{buildroot}%{_unitdir} data/uke-gtk-*.service
mkdir -p %{buildroot}%{_unitdir}/multi-user.target.wants
ln -s ../uke-gtk-usb-protection.service %{buildroot}%{_unitdir}/multi-user.target.wants/uke-gtk-usb-protection.service
ln -s ../uke-gtk-display-white-balance.service %{buildroot}%{_unitdir}/multi-user.target.wants/uke-gtk-display-white-balance.service
desktop-file-validate %{buildroot}%{_datadir}/applications/org.uke.Control.Gtk.desktop

%check
%{buildroot}%{_libexecdir}/uke-control-gtk/session-settings --self-test
pushd ui
export CARGO_PROFILE_RPM_OPT_LEVEL=1 CARGO_PROFILE_RPM_DEBUG=0 CARGO_BUILD_JOBS=2
%cargo_test
%cargo_test -- --manifest-path ukectl/Cargo.toml --lib
popd
pushd native
%global build_rustflags %{build_rustflags} %{provider_link_flags}
%cargo_test
%undefine build_rustflags
popd
for provider in %{uke_gtk_providers}; do
  readelf -d "%{buildroot}%{_libexecdir}/uke-control-gtk/$provider" > provider-linkage.txt
  grep -Fq '(RELR)' provider-linkage.txt
  # Only the kernel capabilities report reads the compressed configuration.
  if grep -Fq '[libz.so.1]' provider-linkage.txt; then
    test "$provider" = uke-kernel-status
  else
    test "$provider" != uke-kernel-status
  fi
done
%{buildroot}%{_libexecdir}/uke-control-gtk/waydroid-installer --version | grep -Fx %{version}
rc=0
%{buildroot}%{_libexecdir}/uke-control-gtk/live-floor invalid || rc=$?
test "$rc" = 64
for p in %{buildroot}%{_datadir}/polkit-1/actions/org.senemos.uke.gtk-*.policy; do
  path=$(sed -n 's|.*exec.path">\([^<]*\)<.*|\1|p' "$p" | head -1)
  test -n "$path" && test -x "%{buildroot}$path" || exit 1
done
for executable in %{buildroot}%{_bindir}/uke-control-gtk %{buildroot}%{_libexecdir}/uke-control-gtk/*; do
  readelf -d "$executable" > client-linkage.txt
  if grep -Ei 'libuke-control-client|libQt[56]|libKF[56]|libstdc[+][+]|libjsoncpp|libpython' client-linkage.txt; then exit 1; fi
done
%{buildroot}%{_bindir}/uke-control-gtk --version | grep -Fx 'Uke Control GTK %{version}'
%{buildroot}%{_bindir}/uke-control-gtk --list-actions | LC_ALL=C sort > installed-actions.txt
LC_ALL=C sort tests/actions.txt | cmp - installed-actions.txt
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
* Mon Dec 28 2026 Uke Maintainers - 2.2.3-1
- Read both supported v1 audio layouts and preserve the saved preferences.
- Share the audio writer lock with Control and check the revision before replacing a file.
- Restore saved audio values in the form and translate its labels and feedback.

* Mon Dec 28 2026 Uke Maintainers - 2.2.2-1
- Skip unused provider libraries and pack relative relocations in native helpers.

* Mon Dec 28 2026 Uke Maintainers - 2.2.1-1
- Wait for charge status helpers without polling and stop unfinished queries.
- Use the strict JSON decoder from the matching Control source.

* Sun Dec 27 2026 Uke Maintainers - 2.2.0-1
- Page long reports and diagnostics to keep text layout responsive.

* Sun Dec 27 2026 Uke Maintainers - 2.1.1-1
- Wait for query activity, bound helper output and validate read-only replies.

* Sat Dec 26 2026 Uke Maintainers - 2.1.0-1
- Preview startup settings and review the last system update.

* Sat Dec 19 2026 Uke Linux Maintainers - 2.0.1-1
- Allow decryption with a six-character Plasma Setup recovery password.

* Wed Dec 16 2026 Uke Linux Maintainers - 2.0.0-1
- Build all screens and helpers in Rust. Use libadwaita for navigation, forms and review.
- Share ukectl request validation and check every executable for unexpected dependencies.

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
