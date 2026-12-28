%global debug_package %{nil}
%global source_name uke-control-qt
Name:           uke-control-gui-qt
Version:        1.114.1
Release:        1%{?dist}
Summary:        Native Kirigami interface for Uke Control
License:        MIT AND GPL-3.0-or-later AND Apache-2.0
BuildRequires:  libplasma
Requires:       (libplasma if plasma-workspace)
Provides:       uke-plasma-controls = %{version}-%{release}
Obsoletes:      uke-plasma-controls < 1.82.0
Conflicts:      uke-kde-plasma-meta < 1.7.0
Source0:        %{source_name}-%{version}.tar.gz
Source1:        uke-control-client-source.tar.gz
Source2:        uke-control-rust-client.tar.gz
Source3:        https://codeload.github.com/KDAB/cxx-qt/tar.gz/refs/tags/v0.10.0#/cxx-qt-0.10.0.tar.gz
Source4:        https://static.crates.io/crates/clang-format/clang-format-0.3.0.crate
Source5:        uke-o82-white-balance-0.3.0.tar.xz
BuildRequires:  pkgconfig(Qt6Widgets) >= 6.12
BuildRequires:  pkgconfig(Qt6DBus) pkgconfig(lcms2)
Requires:       /usr/bin/kscreen-doctor qt6-qtwayland
Requires:       /usr/bin/pactl /usr/bin/uke-shader-cache
Requires:       uke-shader-cache >= 1.8.1
Provides:       uke-o82-white-balance = 0.3.0-2%{?dist}
Provides:       uke-o82-white-balance%{?_isa} = 0.3.0-2%{?dist}
Obsoletes:      uke-o82-white-balance <= 0.3.0-2%{?dist}
Provides:       bundled(crate(cxx-qt)) = 0.10.0
Provides:       bundled(crate(cxx-qt-lib)) = 0.10.0
Provides:       uke-control-qt = %{version}-%{release}
Obsoletes:      uke-control-qt < 1.0.0-3
BuildRequires:  gcc-c++
BuildRequires:  pam-devel
BuildRequires:  pkgconfig(pwquality)
BuildRequires:  pkgconfig(libsystemd)
BuildRequires:  systemd-rpm-macros
BuildRequires:  /usr/bin/dbus-daemon
BuildRequires:  cargo-rpm-macros
BuildRequires:  crate(libc/default) crate(regex/default) crate(serde_json/default)
BuildRequires:  crate(chrono)
BuildRequires:  crate(futures-util/std)
BuildRequires:  crate(sha2/default) >= 0.11
BuildRequires:  crate(ashpd/default) crate(ashpd/screencast) crate(gstreamer/default) crate(gio/default)
BuildRequires:  crate(zbus/service) >= 6.3 crate(zbus/tokio) >= 6.3
BuildRequires:  crate(tokio/io-util) crate(tokio/macros) crate(tokio/net) >= 1.53.3 crate(tokio/rt) crate(tokio/time)
BuildRequires:  crate(tokio/process) crate(tokio/sync)
BuildRequires:  pkgconfig(gstreamer-1.0)
BuildRequires:  gstreamer1-plugins-base
BuildRequires:  crate(serde/default) crate(serde/derive) crate(serde_json/float_roundtrip) crate(serde_json/preserve_order)
BuildRequires:  clang-tools-extra
BuildRequires:  crate(anyhow/default) crate(cc/parallel)
BuildRequires:  rust-codespan-reporting0.11-devel rust-convert_case0.6-devel rust-thiserror1-devel
BuildRequires:  crate(cxx/default) crate(cxx-gen/default)
BuildRequires:  crate(indoc/default) crate(semver/default)
BuildRequires:  crate(proc-macro2/default) crate(quote/default) crate(static_assertions/default)
BuildRequires:  crate(syn/full) crate(syn/extra-traits) crate(which/default)
BuildRequires:  zlib-devel
BuildRequires:  cmake
BuildRequires:  make
BuildRequires:  gettext
BuildRequires:  layer-shell-qt-devel pkgconfig(libdrm)
BuildRequires:  qt6-qtbase-devel
BuildRequires:  qt6-qtdeclarative-devel
BuildRequires:  qt6-qtconnectivity-devel
BuildRequires:  extra-cmake-modules >= 6.6
BuildRequires:  cmake(KF6I18n) >= 6.8
BuildRequires:  kf6-kirigami
BuildRequires:  kf6-kirigami-addons >= 1.9
BuildRequires:  cmake(KF6KirigamiAddons) >= 1.9
BuildRequires:  kf6-qqc2-desktop-style
BuildRequires:  cmake(KF6WidgetsAddons) >= 6.6
BuildRequires:  cmake(KF6IconThemes) >= 6.6
BuildRequires:  cmake(KF6ConfigWidgets) >= 6.6
BuildRequires:  desktop-file-utils
BuildRequires:  plasma-breeze-qt6 plasma-integration breeze-icon-theme
BuildRequires:  adwaita-icon-theme
BuildRequires:  pkgconfig(jsoncpp) binutils jq
Requires:       uke-control(local-media-v1) = 1
Requires:       ukectl >= 3.91.0
Requires:       uke-control(usb-session-v2) = 1
Requires:       uke-control >= 3.124.0
Conflicts:      uke-control >= 3.135.0
Requires:       uke-control(notification-light-v1) = 1
BuildRequires:  qt6-qtsvg
Requires:       qt6-qtsvg
Requires:       uke-control(io-budget-archive-v1) = 1
Requires:       uke-control(face-unlock-quality-v1) = 1
Requires:       uke-control(face-unlock-options-v1) = 1
Requires:       uke-control(face-unlock-fill-v1) = 1
Requires:       uke-control(sensor-selected-v1) = 1
Requires:       uke-control(update-status-v1) >= 1
Requires:       uke-control(slot-selection-v1) >= 1
Requires:       uke-control(frontend-v1) >= 1
Requires:       uke-control(charge-threshold-pair-v1) = 1
Requires:       %{_libexecdir}/uke-control/frontend-request
Requires:       plasma-breeze-qt6
Requires:       plasma-integration
Requires:       breeze-icon-theme
Requires:       qt6-qtdeclarative
Requires:       qt6-qtconnectivity
Requires:       neard >= 0.14
Requires:       polkit
Requires:       uke-charge-control >= 1.4.1-7
Requires:       kf6-kirigami
Requires:       kf6-kirigami-addons >= 1.9
Requires:       kf6-qqc2-desktop-style
Requires:       konsole
Requires:       systemd dnf5 coreutils rpm jq
Requires:       NetworkManager-wifi dnsmasq firewalld
Requires:       gstreamer1-plugins-base gstreamer1-plugins-good gstreamer1-plugins-bad-free
Requires:       pipewire-gstreamer pulseaudio-utils
Requires:       (uke-waydroid-integration >= 0.1.0-8 if waydroid)
Provides:       uke-waydroid-installer = %{version}-%{release}
Provides:       uke-waydroid-installer%{?_isa} = %{version}-%{release}
Provides:       uke-waydroid-installer = 1.6.0-7%{?dist}
Provides:       uke-waydroid-installer%{?_isa} = 1.6.0-7%{?dist}
Obsoletes:      uke-waydroid-installer < 1.6.0-8%{?dist}
Obsoletes:      uke-control-gui-qt-tests < 1.6.0-7%{?dist}

%description
The Plasma tray applet shares charging, display, flashlight and USB controls with the Qt application.
A native Qt 6 Kirigami frontend with a shared Rust client for Uke Control.
Daily task pages provide typed requests, asynchronous observations and explicit
review before applying guarded operations.
The interface also includes its native Waydroid installer.

%post
%{_bindir}/systemctl daemon-reload || :
%{_bindir}/systemctl try-restart uke-usb-protection.service || :

%postun
%{_bindir}/systemctl daemon-reload || :

%posttrans
%systemd_user_posttrans_with_restart uke-motion-screen.service

%prep
%autosetup -n %{source_name}-%{version} -a 1
printf "%%s  %%s\n" 391dc108d3e1117f51c74878dfd46e734358c50c9ca8056efa60c8f1241bfdff "%{SOURCE5}" | sha256sum -c --strict --quiet
tar -xJf "%{SOURCE5}"
printf "%%s  %%s\n" eb54aac200acecdcb65a3eebd2a7f31c37819c82e42c43e6b93ead7cf2087fb7 "%{SOURCE2}" | sha256sum -c --strict
tar -xzf %{SOURCE2} -C ..
catalog=../uke-control/ukectl/data/action-catalog.json
jq -e --slurpfile parameter packaging/channel-parameter.json -f packaging/channel-catalog.jq "$catalog" > "$catalog.tmp"
mv "$catalog.tmp" "$catalog"
(
cd native
%cargo_prep
)
(
cd qt-model
printf '%%s  %%s\n' \
    234d79c8cb8c6ace4e5c83babdfabc916551f1260942c2328c43fb9c5de7bdc7 %{SOURCE3} \
    696283b40e1a39d208ee614b92e5f6521d16962edeb47c48372585ec92419943 %{SOURCE4} | sha256sum --check --strict
tar -xzf %{SOURCE3}
tar -xzf %{SOURCE4}
%cargo_prep
)

%build
%cmake -DBUILD_TESTING=ON -DUKE_CONTROL_SOURCE="$PWD/.control-sdk" -DUKE_FEDORA_SPAWN_COMPAT=ON
%cmake_build
(
cd uke-o82-white-balance-0.3.0
g++ -std=c++20 %{optflags} -Wall -Wextra -Werror main.cpp profile.cpp ambient.cpp $(pkg-config --cflags --libs Qt6Widgets Qt6DBus lcms2) %{build_ldflags} -o uke-o82-white-balance
)

%install
%cmake_install
install -d %{buildroot}%{_prefix}/lib/systemd/user/graphical-session.target.wants
ln -s ../uke-motion-screen.service %{buildroot}%{_prefix}/lib/systemd/user/graphical-session.target.wants/uke-motion-screen.service
install -d %{buildroot}%{_prefix}/lib/systemd/system/plasma-setup.service.wants
ln -s ../uke-first-apps.socket %{buildroot}%{_prefix}/lib/systemd/system/plasma-setup.service.wants/uke-first-apps.socket
install -d %{buildroot}%{_prefix}/lib/systemd/system/multi-user.target.wants
ln -s ../uke-display-white-balance.service %{buildroot}%{_prefix}/lib/systemd/system/multi-user.target.wants/uke-display-white-balance.service
ln -s ../uke-usb-protection.service %{buildroot}%{_prefix}/lib/systemd/system/multi-user.target.wants/uke-usb-protection.service
(
cd uke-o82-white-balance-0.3.0
install -Dpm755 uke-o82-white-balance %{buildroot}%{_bindir}/uke-o82-white-balance
desktop-file-install --set-key=NoDisplay --set-value=true --dir=%{buildroot}%{_datadir}/applications org.uke.O82WhiteBalance.desktop
install -Dpm644 LICENSE %{buildroot}%{_licensedir}/uke-o82-white-balance/LICENSE
install -Dpm644 README.md %{buildroot}%{_docdir}/uke-o82-white-balance/README.md
)
desktop-file-validate %{buildroot}%{_datadir}/applications/org.uke.ControlQt.desktop

%check
test -s %{buildroot}%{_libdir}/qt6/qml/org/uke/FaceLight/libuke_face_light.so
test -s %{buildroot}%{_datadir}/plasma/wallpapers/org.senemos.uke.facelight/contents/ui/Light.qml
test -x %{buildroot}%{_libexecdir}/uke-control-qt/face-brightness
g++ -std=c++20 -fPIC tests/motion-state.cpp $(pkg-config --cflags --libs Qt6Core) -o motion-state-check
./motion-state-check
g++ -std=c++20 -fPIC tests/saver-refresh.cpp $(pkg-config --cflags --libs Qt6Core) -o saver-refresh-check
./saver-refresh-check
test -x %{buildroot}%{_libexecdir}/uke-control-qt/motion-screen
motion=%{buildroot}%{_userunitdir}/uke-motion-screen.service
test "$(readlink %{buildroot}%{_userunitdir}/graphical-session.target.wants/uke-motion-screen.service)" = ../uke-motion-screen.service
grep -Fxq 'ConditionPathExists=%%E/uke-control/motion-screen' "$motion"
grep -Fxq 'ExecStart=%{_libexecdir}/uke-control-qt/motion-screen --service' "$motion"
grep -Fxq 'NoNewPrivileges=yes' "$motion"
grep -Fq "sequences: [StandardKey.Quit]; onActivated: root.close()" src/qml/Main.qml
msgfmt --check --check-format -o /dev/null po/tr/uke-control-qt.po
test "$(grep -c 'SensorSwitch { sensorKey:' src/qml/SensorView.qml)" -eq 14
for key in sar sar_sensor sar_algo pedometer device_orient tilt sig_motion persist_motion_detect persist_stationary_detect screen_down eqm amd device_mode gyro_rot_matrix; do
    test "$(grep -Fc "SensorSwitch { sensorKey: \"$key\"" src/qml/SensorView.qml)" -eq 1
done
test -s %{buildroot}%{_datadir}/polkit-1/rules.d/50-uke-quick-setting.rules
test -s %{buildroot}%{_datadir}/polkit-1/actions/org.senemos.uke.quick-setting.policy
test -s %{buildroot}%{_libdir}/qt6/qml/org/uke/QuickControls/libuke_quick_controls.so
test -s %{buildroot}%{_datadir}/locale/tr/LC_MESSAGES/plasma_applet_org.senemos.uke.controls.mo
jq -e '.KPlugin.Id == "org.senemos.uke.controls" and .KPlugin.Version == "%{version}" and ."X-Plasma-NotificationArea"' %{buildroot}%{_datadir}/plasma/plasmoids/org.senemos.uke.controls/metadata.json
msgfmt --check --check-format -o /dev/null po/tr/plasma_applet_org.senemos.uke.controls.po
bash tests/check-languages.sh "%{buildroot}"
QML_IMPORT_PATH=%{buildroot}%{_libdir}/qt6/qml make test-applet-load
test -s %{buildroot}%{_libdir}/qt6/qml/org/uke/FirstSetup/libuke_first_setup.so
test -s %{buildroot}%{_datadir}/plasma/packages/org.uke.plasmasetup.encryption/metadata.json
test -s %{buildroot}%{_datadir}/plasma/packages/org.uke.plasmasetup.encryption/contents/ui/main.qml
for catalog in po/*/org.uke.plasmasetup.encryption.po po/*/org.uke.plasmasetup.apps.po po/*/org.uke.plasmasetup.face.po; do
    locale=$(basename "$(dirname "$catalog")")
    msgfmt --check --check-format -o /dev/null "$catalog"
    domain=$(basename "$catalog" .po)
    test -s "%{buildroot}%{_datadir}/locale/$locale/LC_MESSAGES/$domain.mo"
done
face=%{buildroot}%{_datadir}/plasma/packages/org.uke.plasmasetup.face
test -s "$face/contents/ui/main.qml"
jq -e '."X-KDE-Weight" > 20 and ."X-KDE-Weight" < 30 and .KPlugin.Id == "org.uke.plasmasetup.face"' "$face/metadata.json"
desktop-file-validate %{buildroot}%{_sysconfdir}/xdg/autostart/org.uke.FirstFace.desktop
# Every message on this page must be present in each compiled catalog.
sed -n 's/^.*i18nd("org.uke.plasmasetup.face", "\([^"]*\)").*$/msgid "\1"/p' "$face/contents/ui/main.qml" | LC_ALL=C sort -u > face-source.ids
test "$(wc -l < face-source.ids)" -eq 5
for catalog in po/*/org.uke.plasmasetup.apps.po; do
    locale=$(basename "$(dirname "$catalog")")
    jq -e --arg key "Name[$locale]" '.KPlugin[$key] | length > 0' "$face/metadata.json"
    mo="%{buildroot}%{_datadir}/locale/$locale/LC_MESSAGES/org.uke.plasmasetup.face.mo"
    msgunfmt --no-wrap "$mo" > face-translations.po
    grep '^msgid "[^"]' face-translations.po | LC_ALL=C sort > face-translated.ids
    test "$(cat face-source.ids)" = "$(cat face-translated.ids)"
done
test -x %{buildroot}%{_libexecdir}/uke-control-qt/first-setup-ready
bash tests/first-setup-releases.sh %{buildroot}%{_libexecdir}/uke-control-qt/first-setup-ready
test -s %{buildroot}%{_prefix}/lib/systemd/system/uke-first-encryption.socket
test -s %{buildroot}%{_prefix}/lib/systemd/system/uke-first-encryption@.service
test -x %{buildroot}%{_libexecdir}/uke-control-qt/first-setup-apps
status=0
%{buildroot}%{_libexecdir}/uke-control-qt/first-setup-apps </dev/null || status=$?
test "$status" -eq 75
jq -e '."X-KDE-Weight" < 190 and .KPlugin.Id == "org.uke.plasmasetup.apps"' %{buildroot}%{_datadir}/plasma/packages/org.uke.plasmasetup.apps/metadata.json
test -s %{buildroot}%{_datadir}/plasma/packages/org.uke.plasmasetup.apps/contents/ui/main.qml
test -L %{buildroot}%{_prefix}/lib/systemd/system/plasma-setup.service.wants/uke-first-apps.socket
test -s %{buildroot}%{_libdir}/qt6/qml/org/uke/FirstSetup/libuke_first_setup.so
test ! -e %{buildroot}%{_datadir}/uke-control-qt/first-setup/kwinrulesrc
%{buildroot}%{_bindir}/uke-o82-white-balance --self-test
desktop-file-validate %{buildroot}%{_datadir}/applications/org.uke.O82WhiteBalance.desktop
grep -Fx NoDisplay=true %{buildroot}%{_datadir}/applications/org.uke.O82WhiteBalance.desktop
for executable in %{buildroot}%{_bindir}/{uke-control-qt,uke-kernel-status} \
    %{buildroot}%{_libexecdir}/uke-control-qt/* \
    %{buildroot}%{_prefix}/lib/NetworkManager/dispatcher.d/90-uke-miracast-name; do
    test -f "$executable" || continue
    if test "$executable" = "%{buildroot}%{_libexecdir}/uke-control-qt/first-setup-ready"; then
        bash -n "$executable"
        continue
    fi
    readelf --dyn-syms -W "$executable" > installed-runtime.symbols
    if grep -E 'UND.*@GLIBC_2[.]45([[:space:]]|$)' installed-runtime.symbols; then exit 1; fi
done
readelf --dyn-syms -W %{buildroot}%{_bindir}/uke-control-qt | grep 'UND.*posix_spawn_file_actions_addchdir_np@GLIBC_2[.]29'
printf 'Qt installed ELF files use the stable glibc spawn ABI.\n'
%ctest
readelf -d %{buildroot}%{_bindir}/uke-control-qt > client-linkage.txt
if grep -F 'libuke-control-client.so' client-linkage.txt; then exit 1; fi
nm -C %{_vpath_builddir}/uke-control-qt > client-symbols.txt
nm %{_vpath_builddir}/uke-qt-desktop-entry.o > entry-symbols.txt
grep -Eq '[[:space:]][Tt][[:space:]]main$' entry-symbols.txt
grep -Eq '[[:space:]]U[[:space:]]uke_qt_toolkit_close$' entry-symbols.txt
if grep -E 'uke::(client|frontend)::' client-symbols.txt; then exit 1; fi
grep -Eq '[[:space:]][Tt][[:space:]]uke_qt_run$' client-symbols.txt
grep -Eq '[[:space:]][Tt][[:space:]]uke_qt_action_guide$' client-symbols.txt
grep -Eq '[[:space:]][Tt][[:space:]]uke_qt_settings_reads_next$' client-symbols.txt
grep -Eq '[[:space:]][Tt][[:space:]]uke_qt_overlay_window_dispatch$' client-symbols.txt
grep -Eq '[[:space:]][Tt][[:space:]]uke_qt_device_information$' client-symbols.txt
grep -Eq '[[:space:]][Tt][[:space:]]uke_qt_monitor_session_sample$' client-symbols.txt
grep -Fq 'RustThemeIcons::refresh()' client-symbols.txt
grep -Fq 'TimePlot::paint(QPainter*)' client-symbols.txt
grep -Fq 'HistoryPlot::paint(QPainter*)' client-symbols.txt
for helper in application-control charge-thresholds display-white-balance quick-setting frequency-control kernel-information miracast-session package-task resource-control waydroid-installer wet-touch-filter; do
    readelf -d "%{buildroot}%{_libexecdir}/uke-control-qt/$helper" > helper-linkage.txt
    if grep -E 'libQt6|libstdc\+\+' helper-linkage.txt; then exit 1; fi
done
resource_helper="%{buildroot}%{_libexecdir}/uke-control-qt/resource-control"
status=0
"$resource_helper" || status=$?
test "$status" -eq 64
status=0
"$resource_helper" memory.swappiness 60 /proc/sys/vm/swappiness 80 || status=$?
test "$status" -eq 77
application_helper="%{buildroot}%{_libexecdir}/uke-control-qt/application-control"
status=0
"$application_helper" '../../system.slice' unused unused normal > application-refusal.json || status=$?
test "$status" -eq 69
jq -e '.schema == "org.uke.qt.application-control.v1" and .persistent == false and .error == "settings_changed"' application-refusal.json
kernel_status="%{buildroot}%{_bindir}/uke-kernel-status"
readelf -d "$kernel_status" > kernel-status.linkage
if grep -E 'libQt6|libstdc' kernel-status.linkage; then exit 1; fi
status=0
"$kernel_status" invalid > kernel-status.stdout 2> kernel-status.stderr || status=$?
test "$status" -eq 64
test ! -s kernel-status.stdout
grep -Fx 'Usage: uke-kernel-status [cpu|gpu|memory|storage|thermal|profiles|diagnostics]' kernel-status.stderr
"$kernel_status" profiles > kernel-status.profiles
grep -Fx 'Kernel capabilities' kernel-status.profiles
grep -Fx 'Application resource management' kernel-status.profiles
dispatcher="%{buildroot}%{_prefix}/lib/NetworkManager/dispatcher.d/90-uke-miracast-name"
readelf -h "$dispatcher" | grep -F AArch64
readelf -d "$dispatcher" > miracast-dispatcher.linkage
if grep -E 'libQt6|libstdc' miracast-dispatcher.linkage; then exit 1; fi
"$dispatcher" invalid down
if "%{buildroot}%{_libexecdir}/uke-control-qt/wet-touch-filter" invalid; then exit 1; else test "$?" = 2; fi
if "%{buildroot}%{_libexecdir}/uke-control-qt/frequency-control" invalid; then exit 1; else test "$?" = 64; fi
if "%{buildroot}%{_libexecdir}/uke-control-qt/charge-thresholds" 80 70; then exit 1; else test "$?" = 64; fi
if test "$(id -u)" -ne 0; then
    if "%{buildroot}%{_libexecdir}/uke-control-qt/charge-thresholds" 70 80; then exit 1; else test "$?" = 77; fi
    if "%{buildroot}%{_libexecdir}/uke-control-qt/package-task" check; then exit 1; else test "$?" = 77; fi
fi
# Retain every build-time test; completed checks are not runtime payload.
for directory in "%{buildroot}%{_libexecdir}/uke-control-qt/tests" "%{buildroot}%{_datadir}/uke-control-qt/tests"; do
    test -d "$directory" && test ! -L "$directory"
    find "$directory" -depth -delete
done

%files
%{_libdir}/qt6/qml/org/uke/FaceLight/
%{_datadir}/plasma/wallpapers/org.senemos.uke.facelight/
%{_libexecdir}/uke-control-qt/face-brightness
%{_libexecdir}/uke-control-qt/motion-screen
%{_prefix}/lib/systemd/user/uke-motion-screen.service
%{_prefix}/lib/systemd/user/graphical-session.target.wants/uke-motion-screen.service
%{_libdir}/qt6/qml/org/uke/QuickControls/
%dir %{_datadir}/plasma/plasmoids/org.senemos.uke.controls/
%{_datadir}/plasma/plasmoids/org.senemos.uke.controls/contents/
%{_datadir}/plasma/plasmoids/org.senemos.uke.controls/metadata.json
%doc %{_datadir}/plasma/plasmoids/org.senemos.uke.controls/SOURCE.md
%{_datadir}/locale/*/LC_MESSAGES/plasma_applet_org.senemos.uke.controls.mo
%license %{_datadir}/plasma/plasmoids/org.senemos.uke.controls/LICENSE
%{_bindir}/uke-o82-white-balance
%{_datadir}/applications/org.uke.O82WhiteBalance.desktop
%license %{_licensedir}/uke-o82-white-balance/
%doc %{_docdir}/uke-o82-white-balance/
%license LICENSE native/Apache-2.0.txt
%doc README.md
%{_bindir}/uke-control-qt
%{_bindir}/uke-kernel-status
%{_libexecdir}/uke-control-qt/kernel-information
%{_libexecdir}/uke-control-qt/boot-selector-settings
%{_libexecdir}/uke-control-qt/charge-thresholds
%{_libexecdir}/uke-control-qt/package-task
%{_libexecdir}/uke-control-qt/frequency-control
%{_libexecdir}/uke-control-qt/wet-touch-filter
%{_libexecdir}/uke-control-qt/display-white-balance
%{_libexecdir}/uke-control-qt/quick-setting
%{_libexecdir}/uke-control-qt/usb-protection
%{_libexecdir}/uke-control-qt/root-encryption
%{_libexecdir}/uke-control-qt/first-setup-ready
%{_libexecdir}/uke-control-qt/first-setup-apps
%{_sysconfdir}/xdg/autostart/org.uke.FirstFace.desktop
%{_datadir}/plasma/packages/org.uke.plasmasetup.face/
%{_datadir}/locale/*/LC_MESSAGES/org.uke.plasmasetup.face.mo
%{_datadir}/plasma/packages/org.uke.plasmasetup.apps/
%{_datadir}/locale/*/LC_MESSAGES/org.uke.plasmasetup.apps.mo
%{_prefix}/lib/systemd/system/uke-first-apps.socket
%{_prefix}/lib/systemd/system/uke-first-apps@.service
%{_prefix}/lib/systemd/system/plasma-setup.service.wants/uke-first-apps.socket
%{_libdir}/qt6/qml/org/uke/FirstSetup/
%{_datadir}/plasma/packages/org.uke.plasmasetup.encryption/
%{_datadir}/locale/*/LC_MESSAGES/org.uke.plasmasetup.encryption.mo
%{_prefix}/lib/systemd/system/uke-first-encryption.socket
%{_prefix}/lib/systemd/system/uke-first-encryption@.service
%{_datadir}/polkit-1/actions/org.senemos.uke.root-encryption.policy
%{_prefix}/lib/pam.d/uke-root-encryption
%{_datadir}/polkit-1/actions/org.senemos.uke.usb-protection.policy
%{_prefix}/lib/systemd/system/uke-usb-protection.service
%{_prefix}/lib/systemd/system/multi-user.target.wants/uke-usb-protection.service
%{_libexecdir}/uke-control-qt/miracast-session
%{_prefix}/lib/firewalld/zones/uke-miracast.xml
%{_prefix}/lib/firewalld/zones/uke-miracast-receive.xml
%{_prefix}/lib/NetworkManager/dispatcher.d/90-uke-miracast-name
%{_libexecdir}/uke-control-qt/resource-control
%{_libexecdir}/uke-control-qt/application-control
%{_datadir}/polkit-1/actions/org.senemos.uke.resource-control.policy
%{_datadir}/polkit-1/actions/org.senemos.uke.frequency-control.policy
%{_datadir}/polkit-1/actions/org.senemos.uke.wet-touch-filter.policy
%{_datadir}/polkit-1/actions/org.senemos.uke.display-white-balance.policy
%{_datadir}/polkit-1/actions/org.senemos.uke.quick-setting.policy
%{_datadir}/polkit-1/rules.d/50-uke-quick-setting.rules
%{_prefix}/lib/systemd/system/uke-display-white-balance.service
%{_prefix}/lib/systemd/system/multi-user.target.wants/uke-display-white-balance.service
%{_datadir}/polkit-1/actions/org.senemos.uke.qt-kernel-information.policy
%{_datadir}/polkit-1/actions/org.senemos.uke.qt-boot-selector.policy
%{_datadir}/polkit-1/actions/org.senemos.uke.qt-charge-thresholds.policy
%{_datadir}/polkit-1/actions/org.senemos.uke.qt-package-task.policy
%{_datadir}/applications/org.uke.ControlQt.desktop
%{_datadir}/icons/hicolor/scalable/apps/org.uke.ControlQt.svg
%{_datadir}/locale/*/LC_MESSAGES/uke-control-qt.mo
%{_libexecdir}/uke-control-qt/waydroid-installer
%{_datadir}/polkit-1/actions/org.senemos.uke.waydroid-installer.policy
%{_prefix}/lib/systemd/system/uke-waydroid-install@.service

%changelog
* Mon Dec 28 2026 Uke Maintainers - 1.114.1-1
- Discard stale alarm, display, power, pen and flashlight readings.
- Stop canceled background jobs, serialize lock-screen brightness changes and limit shared report fields.

* Sun Dec 27 2026 Uke Maintainers - 1.114.0-1
- Add numbered brightness adjustments in Settings and the Plasma widget.

* Sun Dec 27 2026 Uke Maintainers - 1.113.0-1
- Show isolated ADB access when supported by the running USB service.

* Sun Dec 27 2026 Uke Maintainers - 1.112.1-1
- Complete startup screen translations in all 66 supported locales.

* Sun Dec 27 2026 Uke Maintainers - 1.112.0-1
- Scale new desktop frames before repeating them for 60 Hz playback.
- Negotiate 1440p60 and 2160p60 with compatible WFD R2 displays.
- Buffer compressed media ahead of transmission during file playback.
- Offer temporary wireless display visibility with Uke Control 3.126.0.
- Keep Miracast playback and control traffic on the selected Wi-Fi Direct group.

* Sun Dec 27 2026 Uke Maintainers - 1.111.1-1
- Reconnect lift and reading posture when the sensor service restarts.
- Leave the power saver refresh service running when sensors change.

* Sun Dec 27 2026 Uke Maintainers - 1.111.0-1
- Add selected Miracast sources and 1080p60 projection controls.

* Sun Dec 27 2026 Uke Maintainers - 1.110.2-1
- Refresh active motion helpers after an upgrade.

* Sun Dec 27 2026 Uke Maintainers - 1.110.1-1
- Remove the duplicate startup screen module from KDE System Settings.
- Preview the POCO wordmark and animated progress indicator in Uke Control.

* Sun Dec 27 2026 Uke Maintainers - 1.109.3-1
- Announce both Miracast tracks together at the start of a live stream.

* Sun Dec 27 2026 Uke Maintainers - 1.109.2-1
- Recheck Miracast receivers, handle interleaved RTSP requests and bound live video work.

* Sun Dec 27 2026 Uke Maintainers - 1.109.1-1
- Bound helper output in Settings and Plasma and validate USB status before display.
- Update D-Bus and descriptor handling for the charge and casting monitors.
- Make source package timestamps and permissions reproducible.

* Sun Dec 27 2026 Uke Maintainers - 1.109.0-1
- Add home sharing controls and the negotiated USB link speed.

* Sun Dec 27 2026 Uke Maintainers - 1.108.0-1
- Move ADB decisions to KDE and keep USB rows stationary in Plasma.

* Sat Dec 26 2026 Uke Maintainers - 1.107.0-1
- Optionally use 60 Hz in Power Saver and restore the previous panel mode.

* Sat Dec 26 2026 Uke Maintainers - 1.106.0-1
- Add touch keyboard, update time and thermal shutdown simulations to the startup preview.

* Sat Dec 26 2026 Uke Maintainers - 1.105.0-1
- Preview startup settings and review the last system update.

* Sat Dec 26 2026 Uke Maintainers - 1.104.2-1
- Match USB row height to the panel touch target in Plasma.

* Sat Dec 26 2026 Uke Maintainers - 1.104.1-1
- Keep Plasma USB controls and panel dimensions stable on updates.

* Sat Dec 26 2026 Uke Maintainers - 1.104.0-1
- Add optional lock screen edge lighting and a temporary brightness boost for face verification.

* Sat Dec 26 2026 Uke Maintainers - 1.103.1-1
- Recognize versioned Senemos kernel names in both first-setup boot slots.

* Sat Dec 26 2026 Uke Maintainers - 1.103.0-1
- Configure USB sharing after unlock and keep the active connection across screen locks.

* Sat Dec 26 2026 Uke Maintainers - 1.102.0-1
- Add wired USB profiles, file access and computer approval to Settings and Plasma.

* Thu Dec 24 2026 Uke Maintainers - 1.101.0-1
- Restore the complete release history and support release searches.
- Add localized control and Plasma widget catalogs and validate installed translations.

* Thu Dec 24 2026 Uke Maintainers - 1.100.0-1
- Organize settings by task and open individual controls from search.
- Clarify Turkish navigation, review prompts and keyboard settings.

* Wed Dec 23 2026 Uke Maintainers - 1.99.2-1
- Keep keyboard mode and hold delay readable with large text in narrow windows.

* Tue Dec 22 2026 Uke Maintainers - 1.99.1-1
- Recognize the connected DSI panel during DPMS off for lift to wake.

* Mon Dec 21 2026 Uke Maintainers - 1.99.0-1
- Show the battery charging mode reported by UPower in Plasma quick controls.

* Mon Dec 21 2026 Uke Maintainers - 1.98.1-1
- Keep Kirigami slide transitions from tracking rectangle gradients.

* Mon Dec 21 2026 Uke Maintainers - 1.98.0-1
- Add the Hunspell suggestion bar preference for the touch keyboard.

* Mon Dec 21 2026 Uke Maintainers - 1.97.0-1
- Add opt-in lift to wake and a bounded reading posture hold.

* Mon Dec 21 2026 Uke Maintainers - 1.96.2-1
- Match the keyboard defaults for sliding, previews and alternate characters.

* Mon Dec 21 2026 Uke Maintainers - 1.96.1-1
- Refresh sensors after the page transition and skip a page already closed.

* Mon Dec 21 2026 Uke Maintainers - 1.96.0-1
- Offer optional motion, EQM and device state reports with compatible drivers.

* Mon Dec 21 2026 Uke Maintainers - 1.95.1-1
- Register all standard Quit shortcuts in the main window.

* Mon Dec 21 2026 Uke Maintainers - 1.95.0-1
- Read one snapshot of enabled motion and SAR sensors on demand.

* Sun Dec 20 2026 Uke Maintainers - 1.94.0-1
- Apply ambient brightness choices immediately through Plasma.
- Remove the temporary True Tone diagnostic row from the widget.

* Sun Dec 20 2026 Uke Maintainers - 1.93.1-1
- Process queued Plasma changes after the current display notification finishes.

* Sun Dec 20 2026 Uke Maintainers - 1.93.0-1
- Choose an automatic brightness profile and adjust warmth in five steps in Plasma.

* Sun Dec 20 2026 Uke Maintainers - 1.92.0-1
- Keep motion and proximity controls alongside optional Plasma face setup.

* Sun Dec 20 2026 Uke Maintainers - 1.91.2-1
- Compare each compiled face setup catalog with the installed QML messages.

* Sun Dec 20 2026 Uke Maintainers - 1.91.1-1
- Keep face setup controls touch-sized and ignore account teardown signals.

* Sun Dec 20 2026 Uke Maintainers - 1.91.0-1
- Add firmware-aware motion and proximity switches to Sensors.

* Sat Dec 19 2026 Uke Maintainers - 1.90.3-1
- Keep the existing recovery passphrase requirement during setup.
- Allow the signed boot acceptance tool to resolve first-boot metadata.

* Sat Dec 19 2026 Uke Maintainers - 1.90.1-1
- Keep Plasma Setup fullscreen and resize its wizard card for the keyboard.
- Offer 30 optional applications with download and installation progress.
- Report password strength and verify initial boot approval through the kernel updater.

* Sat Dec 19 2026 Uke Maintainers - 1.89.0-1
- Offer five optional applications at the end of Plasma Setup.
- Resize the setup window to the available area when the on-screen keyboard opens.

* Sat Dec 19 2026 Uke Maintainers - 1.88.5-1
- Allow explicit reuse of a six-character account password for disk recovery on compatible kernels.
- Allow decryption using the original short recovery password.

* Sat Dec 19 2026 Uke Maintainers - 1.88.4-1
- Let Plasma Setup enroll a separate disk recovery password when the account password is too short.
- Ship the compact enrollment page and its KDE translations in the existing Qt package.

* Fri Dec 18 2026 Uke Maintainers - 1.88.3-1
- Refresh the tray icon when the desktop icon theme changes.

* Fri Dec 18 2026 Uke Maintainers - 1.88.2-1
- Use the Plasma compact representation for tray icon sizing and theme changes.

* Thu Dec 17 2026 Uke Maintainers - 1.88.1-1
- Correct stale color and keyboard feedback and report Wi-Fi Direct negotiation timeouts.

* Thu Dec 17 2026 Uke Maintainers - 1.88.0-1
- Start Wi-Fi Direct while preparing the source, update the tray icon and expose manual warmth and color sensor status.

* Thu Dec 17 2026 Uke Maintainers - 1.87.1-1
- Show the next alarm in the time editor when following alarms.

* Thu Dec 17 2026 Uke Maintainers - 1.87.0-1
- Add alarm-based overnight charging, VRR steps, Miracast media and manual keyboard mode.
- Keep Plasma controls responsive during verified changes.

* Thu Dec 17 2026 Uke Maintainers - 1.86.0-1
- Apply scoped Plasma settings from an unlocked local administrator session.
- Use the symbolic tablet icon and align the rotation switch with other rows.

* Wed Dec 16 2026 Uke Maintainers - 1.85.1-1
- Stabilize VRR selector sizing in the Plasma popup.

* Wed Dec 16 2026 Uke Maintainers - 1.85.0-1
- Select the internal display VRR policy from the Plasma applet.

* Wed Dec 16 2026 Uke Maintainers - 1.84.0-1
- Add night charging, touch, sleep, USB access, serial and Miracast controls to Plasma.
- Add seven white balance levels and a runtime-only VRR floor on supported kernels.

* Wed Dec 16 2026 Uke Maintainers - 1.83.1-1
- Recognize Dev for updates and use the Stable and Dev channel choices from ukectl.

* Wed Dec 16 2026 Uke Maintainers - 1.83.0-1
- Add paired charging limits, three flashlight levels and display and USB switches to Plasma.
- Show the attached Pogo keyboard and connected Focus Pen.

* Wed Dec 16 2026 Uke Maintainers - 1.82.1-1
- Keep the rotation selector stable when the tray changes width.

* Wed Dec 16 2026 Uke Maintainers - 1.82.0-1
- Ship Plasma quick controls with the Qt frontend and share its display and torch clients.

* Tue Dec 15 2026 Uke Maintainers - 1.81.0-1
- Confirm disk encryption in Plasma Setup on eligible factory images.

* Sun Dec 13 2026 Uke Maintainers - 1.80.0-1
- Offer guarded Linux root encryption and decryption on compatible kernels.

* Sun Dec 13 2026 Uke Maintainers - 1.79.1-1
- Keep the camera preview still until a frame arrives and hide the redundant white balance launcher.

* Sun Dec 13 2026 Uke Maintainers <75160848+MCC45TR@users.noreply.github.com> - 1.79.0-1
- Add lock screen USB restrictions and charge-only mode.

* Sun Dec 13 2026 Uke Maintainers <75160848+MCC45TR@users.noreply.github.com> - 1.78.1-1
- Save notification light changes made through accessibility actions.

* Sat Dec 12 2026 Uke Maintainers <75160848+MCC45TR@users.noreply.github.com> - 1.78.0-1
- Configure desktop notification patterns, colours, brightness and duration.

* Sat Dec 12 2026 Uke Maintainers <75160848+MCC45TR@users.noreply.github.com> - 1.77.0-1
- Add key preview, slide to hide, ANSI layout and number pad options.
- Allow up to 70 percent keyboard height in static mode.

* Sat Dec 12 2026 Uke Maintainers <75160848+MCC45TR@users.noreply.github.com> - 1.76.0-1
- Illustrate each face enrollment instruction beside the live preview.

* Sat Dec 12 2026 Uke Maintainers <75160848+MCC45TR@users.noreply.github.com> - 1.75.0-1
- Add local Dolby Vision and Dolby Atmos playback controls.

* Sat Dec 12 2026 Uke Maintainers <75160848+MCC45TR@users.noreply.github.com> - 1.74.1-1
- Show the whole front camera frame and clarify face enrollment guidance.

* Sat Dec 12 2026 Uke Maintainers <75160848+MCC45TR@users.noreply.github.com> - 1.74.0-1
- Let users control face movement prompts and show the matching capture guide.

* Sat Dec 12 2026 Uke Maintainers <75160848+MCC45TR@users.noreply.github.com> - 1.73.0-1
- Group keyboard layout, appearance, static mode, touchpad and PC keyboard preferences.

* Sat Dec 12 2026 Uke Maintainers <75160848+MCC45TR@users.noreply.github.com> - 1.72.0-1
- Add startup preferences for supported Android and Fedora installations.

* Sat Dec 12 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.71.1-1
- Save keyboard switch changes made through accessibility actions.

* Sat Dec 12 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.71.0-1
- Add the Tab key setting for the normal Uke keyboard.

* Sat Dec 12 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.70.1-1
- Keep enrollment disabled until available and create pages in the window scene.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.70.0-1
- Add a Keyboard page for Plasma preferences and Uke keyboard modes.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.69.0-1
- Compare completed CPU and Adreno Vulkan inference runs with matching inputs.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.68.0-1
- Select a foreground Plasma window for pressure-aware background commands.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.67.0-1
- Add an opt-in CPU launch hint shortcut to Application Profiles.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.66.0-1
- Add independent red and blue reductions and ambient white balance strength.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.65.0-1
- Add the KWin hardware overlay fallback and video scanout controls.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.64.0-1
- Run background commands with limits on the selected storage device.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.63.0-1
- Display the journal time window in a saved diagnostic report summary.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.62.0-1
- Launch the selected Flatpak branch with a temporary Mesa shader cache.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.61.0-1
- Launch background commands with system or foreground application pressure monitoring.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.60.1-1
- Save the active-recording preference when the switch is operated through accessibility.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.60.0-1
- Configure fallback order and return timing for audio devices and microphones.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.59.0-1
- Create Plasma menu launchers for FEX applications with per-app graphics options.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.58.0-1
- Convert local HDR videos to SDR with optional Iris H.264 hardware encoding.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.57.0-1
- Show audio formats reported by connected DisplayPort and HDMI receivers.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.56.0-1
- Expose context size, cache format, and Adreno layer placement for local AI.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.55.0-1
- Preview and confirm old automatic Mesa cache cleanup for the selected Flatpak branch.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.54.0-1
- Add Mesa shader cache shortcuts for installed Flatpak applications and branches.

* Tue Dec 08 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.53.0-1
- Improve the face enrollment preview and describe why capture is waiting.

* Tue Dec 08 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.52.0-1
- Guide face enrollment through a blink and a head turn.

* Mon Dec 07 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.51.0-1
- Show a live face guide and capture progress during enrollment.

* Sat Dec 05 2026 Uke Linux Maintainers - 1.50.0-1
- Archive a folder from Storage with the selected background I/O limits.

* Sat Dec 05 2026 Uke Linux Maintainers - 1.49.0-1
- Save the current local diagnostic summary or comparison as text.

* Sat Dec 05 2026 Uke Linux Maintainers - 1.48.0-1
- Add per-stream microphone selection for active recordings.

* Sat Dec 05 2026 Uke Linux Maintainers - 1.47.0-1
- Move active playback between available PipeWire outputs.

* Sat Dec 05 2026 Uke Linux Maintainers - 1.46.1-1
- Keep live charging measurements running when the threshold settings refresh.
- Refresh cable-specific charging observations when the wired source changes.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.46.0-1
- Add enrollment and removal for Plasma face unlock.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.45.0-1
- Sample only the selected channel in Sensor Monitor.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.44.0-1
- Create desktop shortcuts with per-application transparent huge page policy.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.43.0-1
- Add cancellable background file copies with selectable storage limits.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.42.0-1
- Read grouped boot events on demand in System Errors.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.41.0-1
- Copy the visible local diagnostic summary or comparison to the clipboard.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.40.0-1
- Run selected local GGUF models with the Fedora native helper.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.39.0-1
- Match the built-in display refresh rate across multiple local videos.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.38.0-1
- Review and apply storage retention for old automatic Mesa shader caches.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.37.0-1
- Show the observed USB Power Delivery contract and firmware-reported HVDCP type in the charging view.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.36.0-1
- Open local videos with automatic panel refresh matching from Display settings.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.35.0-1
- Compare display-mode budgets with selected connectors excluded.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.34.0-1
- Create a per-application Mesa shader cache shortcut from Application profiles.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.33.1-1
- Enable screen-reader activation of both audio device tabs.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.33.0-1
- Select the default microphone without listing playback monitor sources.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.32.1-1
- Select the default PipeWire audio output and reflect local device events, including translated sessions.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.31.0-1
- Control time-limited loopback KRDP desktop sharing from Connections.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.30.0-1
- Review and manage personal KWin graphics fallbacks from Display preferences.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.29.0-1
- Open and compare completed diagnostic report folders from Logs and support files.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.28.0-1
- Add on-demand per-device runtime power samples to Kernel diagnostics.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.27.0-1
- Show each internal UFS logical unit's capacity and block size in Device information.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.26.0-1
- Add on-demand UFS error counter samples to the Storage page.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.25.1-1
- Verify wired input before and after reading the charge pump.

* Fri Dec 04 2026 Uke Linux Maintainers - 1.25.0-1
- Show the reported USB-C liquid detection state in the charging panel.

* Thu Dec 03 2026 Uke Linux Maintainers - 1.24.0-1
- Consolidate the existing O82 white-balance application and its tests.

* Thu Dec 03 2026 Uke Linux Maintainers - 1.23.1-1
- Retry one briefly rate-limited read of the charging thresholds.

* Thu Dec 03 2026 Uke Linux Maintainers - 1.23.0-1
- Show the available firmware charge-pump input current and voltage readings.
- Explain the ready state for firmware charge range writes.

* Thu Dec 03 2026 Uke Linux Maintainers - 1.22.0-1
- Keep battery and adapter power readings on one charging connection.
- Report signed battery power from voltage and current when the driver omits power.

* Thu Dec 03 2026 Uke Linux Maintainers - 1.21.0-1
- Offer tablet-mode rotation on supported Uke Control installations.

* Thu Dec 03 2026 Uke Linux Maintainers - 1.20.1-1
- Exercise explicit night charging mode and time validation in the full guide test.

* Thu Dec 03 2026 Uke Linux Maintainers - 1.20.0-1
- Copy displayed NFC text and reviewed web addresses to the clipboard.

* Thu Dec 03 2026 Uke Linux Maintainers - 1.19.0-1
- Show adaptive night charging enrollment and its service status.
- Review and set a wake time where the installed Core supports the schedule.

* Thu Dec 03 2026 Uke Linux Maintainers - 1.18.0-1
- Let users review a web address read from NFC before opening the browser.

* Thu Dec 03 2026 Uke Linux Maintainers - 1.17.0-1
- Show the display mode budget for a selected RGB colour depth in USB settings.

* Thu Dec 03 2026 Uke Linux Maintainers - 1.16.0-1
- Make the supported firmware night charging policy available in Charging.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.15.0-1
- Show the firmware charge-pump mode and status when the tablet reports them.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.14.4-1
- Own settings read admission, queueing and completion in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.14.3-1
- Generate action guides and parameter choices in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.14.2-1
- Start the desktop application through a Rust process entry point.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.14.1-1
- Manage Kernel Manager page changes, sample scheduling and completion in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.14.0-1
- Report internal UFS health and WriteBooster status in Device Information.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.53-1
- Group device inventory and hardware status in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.52-1
- Manage display overlay session events and frame sampling in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.51-1
- Build the Kernel Manager and battery-history chart items in Rust with native Qt painting.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.49-1
- Filter bilingual action search results and group the settings catalog in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.48-1
- Track recent pressure, power profile and resource changes in Rust.
- Generate bounded Kernel Manager session reports from Rust observations.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.46-1
- Interpret Uke Control Qt startup options and dispatch in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.45-1
- Discover fitted component identities and whole-device UFS capacity through Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.44-1
- Discover and classify device-information sensors through Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.43-1
- Move device-tree identity and installed memory region parsing to Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.42-1
- Build the overlay service through the supported zbus 6 builder API.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.41-1
- Use the shared Rust DRM provider for the display overlay's built-in panel.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.40-1
- Serve the overlay's session-bus endpoint and handle screen-unlock events in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.39-1
- Manage the KWin FPS effect through a native Rust session-bus client.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.38-1
- Move display frame event validation and refresh-rate calculation to Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.37-1
- Move the display overlay controller and owner tracking to Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.36-1
- Retain NetworkManager transition coverage on the native link implementation.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.35-1
- Monitor charging kernel events and schedule readings in a Rust worker.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.34-1
- Activate and release the volatile Miracast NetworkManager link in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.33-1
- Move Wi-Fi Direct scan lifetime and receiver discovery into Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.32-1
- Handle PowerDevil brightness requests and display events in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.31-1
- Handle interrupted event descriptor waits in the ARM64 tests.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.30-1
- Send notification light requests and validate the service response in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.29-1
- Read and select existing UPower battery history in the Rust worker.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.28-1
- Move flashlight requests and response validation to the Rust D-Bus client.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.27-1
- Build bounded action observations and validate Settings responses in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.26-1
- Use shared Rust capture notifications for action, Settings and sensor reads.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.25-1
- Sample kernel resources and power profiles through a native monitoring worker.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.24-1
- Drive sensor reads through shared Core capture readiness and Rust completion events.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.23-1
- Normalize sensor reports and keep selected observations in the Rust model.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.22-1
- Assemble Kernel Manager samples, rates and application metrics in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.21-1
- Keep monitoring history and chart projection in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.20-1
- Calculate kernel CPU activity deltas in Rust.
- Assert the compiled release identity through the bundled changelog and rendered card.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.19-1
- Manage the Miracast media sender and its address handoff in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.18-1
- Verify reviewed Kernel Manager settings and helper readbacks in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.17-1
- Launch the display overlay and approved KDE modules through Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.16-1
- Run display profile retention, readback and preference jobs in Rust.
- Stabilize the Waydroid cancellation fixture in parallel test runs.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.15-1
- Use native Rust jobs for infrared sends and hardware preferences.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.14-1
- Manage NFC scan admission and the distribution reader service in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.13-1
- Run charging threshold and USB developer actions with the Rust worker.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.12-1
- Run kernel information reads with the Rust worker.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.11-1
- Run Qt software-update tasks with the native Rust process runner.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.10-1
- Run and supervise the Waydroid desktop helper processes in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.9-1
- Parse Waydroid status and operation outcomes in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.8-1
- Manage Miracast discovery and sender events in Rust.
- Link spawn working-directory handling to the stable glibc alias.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.7-1
- Interpret USB developer status and storage partitions in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.6-1
- Use Rust for charging telemetry, hardware provider checks, and notification light requests.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.5-1
- Share native Rust routines for journal reports, update results, NFC text and chart projections.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.4-1
- Link zlib with the native resource model and use Rust for the Miracast device name dispatcher.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.3-1
- Share native resource reports across Kernel Manager and the kernel status command.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.2-1
- Use Rust for application scope discovery, preset review, and runtime readback.

* Wed Dec 02 2026 Uke Linux Maintainers - 1.13.1-1
- Use shared Rust validation for CPU, memory, and storage settings and counter rates.

* Tue Dec 01 2026 Uke Linux Maintainers - 1.13.0-1
- Add native Miracast screen mirroring and desktop extension with system audio.

* Tue Dec 01 2026 Uke Linux Maintainers - 1.11.1-1
- Open the Fedora Miracast sender from Display preferences.

* Tue Dec 01 2026 Uke Linux Maintainers - 1.10.0-1
- Show night charging, pack authentication, USB-C short-circuit latch and connector temperatures.

* Tue Dec 01 2026 Uke Linux Maintainers - 1.9.0-1
- Apply reviewed charging thresholds in the Qt interface.

* Mon Nov 30 2026 Uke Linux Maintainers - 1.8.0-1
- Edit charging start and stop percentages independently and review them as a pair.

* Mon Nov 30 2026 Uke Linux Maintainers - 1.7.11-1
- Run the Waydroid installation and status commands in Rust.

* Mon Nov 30 2026 Uke Linux Maintainers - 1.7.10-1
- Normalize bounded battery history readings in Rust.
- Import the icon model headers and Qt types through the CXX-Qt 0.10 API.

* Mon Nov 30 2026 Uke Linux Maintainers - 1.7.9-1
- Resolve the active desktop icon roles from a Rust QObject.

* Mon Nov 30 2026 Uke Linux Maintainers - 1.7.8-1
- Choose the desktop launch mode and validate simulation startup in Rust.

* Mon Nov 30 2026 Uke Linux Maintainers - 1.7.7-1
- Share Rust fixture validation and parse release notes in Rust.

* Mon Nov 30 2026 Uke Linux Maintainers - 1.7.6-1
- Port CPU and GPU observations and guarded frequency changes to Rust.

* Mon Nov 30 2026 Uke Linux Maintainers - 1.7.5-1
- Load the action catalog and launch reviewed terminal requests through the Rust client.
- Keep the earlier C++ client as a build-time plan comparison fixture.

* Mon Nov 30 2026 Uke Linux Maintainers - 1.7.4-1
- Use the shared Rust Control client for reviewed plans and background observations.

* Mon Nov 30 2026 Uke Linux Maintainers - 1.7.3-1
- Port settings action routing, wet touch, kernel observations and package request dispatch to Rust.

* Sun Nov 29 2026 Uke Linux Maintainers - 1.7.2-1
- Link the GUI client adapter into the application for compatibility with the unified Rust backend.

* Sat Nov 28 2026 Uke Linux Maintainers - 1.7.1-1
- Report the compiled product version and check the attached USB partner for developer sessions.

* Sat Nov 28 2026 Uke Linux Maintainers - 1.7.0-2
- Add USB developer serial-session controls to USB Management.

* Sat Nov 28 2026 Uke contributors - 1.6.0-29
- Add system journal findings, kernel highlights and live factory profiles.
- Expose sleep CPU hotplug and the next-boot DSC experiment.

* Sat Nov 28 2026 Uke contributors - 1.6.0-28
- Expose the wet touch filter when the fitted driver provides it.

* Fri Nov 27 2026 Uke contributors - 1.6.0-22
- Read sensor identities and functions without taking live samples.
- Show the principal device specifications when opening the inventory.

* Fri Nov 27 2026 Uke contributors - 1.6.0-20
- Consolidate battery and USB settings and add local light, display and infrared controls.
- Add a graphical update flow and a cached device inventory.

* Fri Nov 27 2026 Uke contributors - 1.6.0-18
- Send accessibility switch actions through the confirmed flashlight state.
- Align storage monitoring panels and scale the graphs to recorded samples.

* Fri Nov 27 2026 Uke contributors - 1.6.0-16
- Group daily settings on the overview and align charging thresholds and battery readings.
- Control the flashlight directly through the active-session service.
- Show negotiated DisplayPort speed and Linux partitions, and stabilize storage plots.
- Share panel spacing and offer a reviewed return to the accepted boot slot.

* Fri Nov 27 2026 Uke contributors - 1.6.0-13
- Highlight key device readings and keep technical details expandable.
- Separate the running and next boot slots and label cached readings.

* Fri Nov 27 2026 Uke contributors - 1.6.0-11
- Use responsive settings cards and native controls for reviewed preferences.
- Explain the available flashlight levels and percentage requests in English and Turkish.
- Use the signed Control SDK during AArch64 builds while Rawhide repairs its TEE dependency.

* Thu Nov 19 2026 Uke contributors - 1.6.0-8
- Ship the existing Waydroid installer with its Qt frontend.
- Keep the versioned capabilities, unit, authorization and native checks.

* Wed Nov 11 2026 Uke contributors - 1.6.0-7
- Keep all native interface checks in the build and retire the runtime test RPM.
- Preserve the Qt interface and Waydroid installer sources and behavior.

* Thu Nov 05 2026 Uke contributors - 1.6.0-6
- Bound transient telemetry identities and separate restarted application counters.

* Thu Nov 05 2026 Uke contributors - 1.6.0-5
- Keep current readings in chart cards and disclose graph selection on demand.

* Thu Nov 05 2026 Uke contributors - 1.6.0-4
- Initialize hidden numeric editors for categorical and unavailable providers.

* Thu Nov 05 2026 Uke contributors - 1.6.0-3
- Bound application enumeration and remember the last manually selected preset.
- Keep application CPU/memory graphs beside resource controls and remove thermal mirrors by provider.

* Thu Nov 05 2026 Uke contributors - 1.6.0-2
- Inspect bounded DRM client counters and deduplicate hwmon temperature sources.
- Export bounded session reports and exercise new resource controls in QML fixtures.

* Thu Nov 05 2026 Uke contributors - 1.6.0-1
- Add kernel resource pages, pressure and I/O graphs, residency and capability explanations.
- Add reviewed runtime policies and user application resource presets with readback.
- Provide readable kernel resource information in the terminal.

* Thu Nov 05 2026 Uke contributors - 1.5.0-5
- Require the qualified ARM64-only media integration whenever Waydroid is installed.

* Thu Nov 05 2026 Uke contributors - 1.5.0-4
- Retain the queued telemetry-result race fix and its isolated regression check.

* Thu Nov 05 2026 Uke contributors - 1.5.0-3
- Retain the latest delivered Kernel Manager review, graph and initial-read fixes.

* Thu Nov 05 2026 Uke contributors - 1.5.0-2
- Verify active startup and reload packaged settings when repairing an installation.
- Refuse implicit kernel-profile replacement and preserve unknown Android editions.

* Thu Nov 05 2026 Uke contributors - 1.5.0-1
- Add graphical GAPPS/Vanilla installation, durable progress and native launch.
- Preserve existing Android data and expose private Google registration help.

* Thu Nov 05 2026 Uke contributors - 1.4.0-4
- Keep the authorized initial device read when monitoring pauses and wait for delivered results in live checks.
- Keep graphs near the current measurements and disclose monitoring/source details on demand.

* Thu Nov 05 2026 Uke contributors - 1.4.0-3
- Limit review dialogs and sensor selection to the visible settings page.
- Exercise a reviewed GPU request after visiting the CPU page.

* Thu Nov 05 2026 Uke contributors - 1.4.0-2
- Offer explicit advertised limits and preserve fractional MHz in frequency controls.
- Show the selected sensor value and source state beside its graph.

* Thu Nov 05 2026 Uke contributors - 1.4.0-1
- Add Senemos Kernel Manager with live CPU, GPU and sensor graphs beside their controls.
- Restrict reviewed frequency requests to advertised policies with stale-state checks and readback.
- Combine memory/swap and sleep/wake observations with their related preferences.

* Wed Nov 04 2026 Uke contributors - 1.3.0-6
- Convert the observed Qt role value to the shared SDK's string type.

* Wed Nov 04 2026 Uke contributors - 1.3.0-5
- Keep role and reader controls above detailed cards and start role requests from observed state.
- Condense accessory details behind native disclosure controls.

* Wed Nov 04 2026 Uke contributors - 1.3.0-4
- Enforce read-only mode for explicit reader-service startup in C++ and QML.

* Wed Nov 04 2026 Uke contributors - 1.3.0-3
- Align the executable version and add opt-in rendering of actual installed kernel information.

* Wed Nov 04 2026 Uke contributors - 1.3.0-2
- Require the original neard backend and offer explicit authorized service startup.
- Bound privileged reads independently and keep cancellation asynchronous.

* Wed Nov 04 2026 Uke contributors - 1.3.0-1
- Show kernel-backed dock details and verified charging settings through a fixed read-only helper.
- Add bounded explicit NDEF reading through the original Qt NFC backend and distinguish the built-in tag.
- Expose the charge-limit request and explain automatic Type-C handling without disabling the connection.

* Wed Nov 04 2026 Uke contributors - 1.2.0-5
- Bind chart colours to the actual inherited Kirigami theme context.

* Wed Nov 04 2026 Uke contributors - 1.2.0-4
- Improve plot-axis contrast using native foreground colours.
- Show single preferences directly and preserve drafts when refreshing observations.

* Wed Nov 04 2026 Uke contributors - 1.2.0-3
- Keep incomplete boot evidence visible and block daily slot changes until consistent.
- Preserve topic-read ownership during rapid navigation and retain explicit other-slot requests.

* Wed Nov 04 2026 Uke contributors - 1.2.0-2
- Preserve native Back navigation and avoid invalid initial file selections.
- Refine reported measurements, unsupported-state handling and topic information density.

* Wed Nov 04 2026 Uke contributors - 1.2.0-1
- Replace command-oriented daily pages with grouped settings topics and information tiles.
- Add bounded read-only UPower battery history and semantic preference controls.

* Wed Nov 04 2026 Uke contributors - 1.1.0-2
- Add readable A/B kernel status cards and reviewed next-boot selection guides.
- Require the matched status/selection backend and retain native field wrapping.

* Wed Nov 04 2026 Uke contributors - 1.1.0-1
- Redesign Qt navigation around nine task areas and a responsive overview.
- Add a filtered action catalog and staged read, preference and review guides.
- Track read options and stale observations while retaining native Kirigami controls.

* Wed Nov 04 2026 Uke contributors - 1.0.0-8
- Resolve native navigation handle icons across Breeze and Adwaita naming.
- Exercise drawer opening, closing and the themed handle bindings.

* Wed Nov 04 2026 Uke contributors - 1.0.0-7
- Isolate appearance tests from session-wide KDE default configuration paths.

* Wed Nov 04 2026 Uke contributors - 1.0.0-6
- Give native form actions and plain-text information explicit accessible names.
- Clarify terminal read options and clear stale errors before related reads.

* Wed Nov 04 2026 Uke contributors - 1.0.0-5
- Refine daily task guidance and charging/flashlight theme aliases.
- Wait for native page transitions and add optional installed provider reads.

* Wed Nov 04 2026 Uke contributors - 1.0.0-4
- Add semantic theme icons, clearer request controls and daily channel selection.
- Verify alternative themes and ship optional installed UI regression checks.

* Tue Nov 03 2026 Uke contributors - 1.0.0-3
- Publish the Qt GUI under its canonical name with matched backend requirements.

* Mon Nov 02 2026 Uke contributors - 1.0.0-2
- Package the Kirigami interface and run standalone native UI checks.

* Sun Nov 01 2026 Uke contributors - 1.0.0-1
- Add the native Qt Widgets frontend with Breeze style and reviewed requests.
