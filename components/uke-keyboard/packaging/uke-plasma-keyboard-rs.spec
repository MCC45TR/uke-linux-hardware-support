Name:           uke-plasma-keyboard-rs
Version:        6.38.7
Release:        1%{?dist}
Summary:        Uke virtual keyboard provider for Plasma Wayland
License:        MIT AND Apache-2.0 AND (Apache-2.0 OR MIT) AND LGPL-2.1-or-later AND MIT-CMU AND Unicode-3.0 AND GPL-2.0-or-later AND GPL-2.0-only
Source0:        %{name}-%{version}.tar.gz
Source1:        %{name}-%{version}-vendor.tar.gz
Source2:        %{name}-dictation-model.tar.gz

BuildRequires:  cargo
BuildRequires:  rust
BuildRequires:  gcc-c++
BuildRequires:  hunspell
BuildRequires:  hunspell-en-US
BuildRequires:  libepoxy-devel
BuildRequires:  libdrm-devel
BuildRequires:  pkgconfig(egl)
BuildRequires:  lld
BuildRequires:  binutils
BuildRequires:  qt6-linguist
BuildRequires:  diffutils
BuildRequires:  qt6-qtbase-private-devel
BuildRequires:  qt6-qtdeclarative-devel
BuildRequires:  kwin-devel = 6.8.4
BuildRequires:  kf6-kconfig-devel
BuildRequires:  kf6-kcoreaddons-devel
BuildRequires:  kf6-kwindowsystem-devel
BuildRequires:  pkgconfig(Qt6Quick)
BuildRequires:  pkgconfig(Qt6Widgets)
BuildRequires:  pkgconfig(Qt6DBus)
BuildRequires:  kf6-kirigami
BuildRequires:  pkgconfig(Qt6Test)
BuildRequires:  pkgconfig(Qt6Sql)
BuildRequires:  pkgconfig(dbus-1)
BuildRequires:  pkgconfig(libudev)
BuildRequires:  pkgconfig(wayland-client)
BuildRequires:  pkgconfig(xkbcommon)
BuildRequires:  pkgconfig(libpulse-simple)
BuildRequires:  desktop-file-utils
BuildRequires:  plasma-keyboard
BuildRequires:  sox

Requires:       kwin >= 6.8
Requires:       layer-shell-qt
Requires:       kf6-kirigami
Requires:       plasma-nm
Requires:       plasma-pa
Requires:       plasma-workspace
Requires:       kf6-bluez-qt
Requires:       /usr/bin/kreadconfig6
Requires:       plasma-keyboard
Requires:       qt6-qtvirtualkeyboard
Requires:       %{_libdir}/qt6/plugins/sqldrivers/libqsqlite.so
Requires:       qt6-qtwayland
Requires:       qt6-qtmultimedia
Requires:       qt6-qtsvg
Recommends:     hunspell-tr
Recommends:     hunspell-en-US
Recommends:     hunspell-ru
Recommends:     %{name}-dictation = %{version}-%{release}

%description
A Rust and Qt Quick on-screen keyboard provider for Plasma Wayland.
The provider can be selected in Plasma's Virtual Keyboard settings.

%package dictation
Summary:        Offline dictation for the Uke virtual keyboard
License:        MIT AND Apache-2.0 AND Unicode-3.0 AND Zlib
Requires:       %{name} = %{version}-%{release}
%description dictation
Local microphone dictation with a multilingual model. The recognizer starts
on demand and processes speech on the device.

%prep
%setup -q -n %{name}-%{version}
test "$(cat VERSION)" = "%{version}"
test "$(cat packaging/KWIN_VERSION)" = "6.8.4"
tar -xzf %{SOURCE1}
tar -xzf %{SOURCE2}
mkdir -p .cargo
cat >.cargo/config.toml <<'CARGO'
[source.crates-io]
replace-with = "vendor"

[source.vendor]
directory = "vendor"
CARGO

%build
export CARGO_PROFILE_RELEASE_DEBUG=line-tables-only
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-Clink-arg=-fuse-ld=lld"
cargo build --release --frozen --features qt-panel --bin %{name}
bash packaging/build-kwin-static-pointer.sh target/kwin-extension
bash packaging/build-settings.sh target/settings "%{_datadir}/%{name}"
cargo build -j2 --release --frozen --features dictation --bin uke-keyboard-dictation

%install
install -Dpm0644 packaging/50-uke-keyboard.conf %{buildroot}%{_prefix}/lib/systemd/user/plasma-login-kwin_wayland.service.d/50-uke-keyboard.conf
bash packaging/build-translations.sh "%{buildroot}%{_datadir}/%{name}/i18n"
install -Dpm0644 packaging/72-uke-keyboard-mouse.rules %{buildroot}%{_prefix}/lib/udev/rules.d/72-uke-keyboard-mouse.rules
install -Dpm0755 target/release/%{name} %{buildroot}%{_bindir}/%{name}
install -Dpm0755 target/kwin-extension/uke_static_pointer.so \
    %{buildroot}%{_qt6_plugindir}/kwin/plugins/uke_static_pointer.so
install -Dpm0755 target/kwin-extension/uke_effect_keyboard.so \
    %{buildroot}%{_qt6_plugindir}/kwin/plugins/uke_effect_keyboard.so
install -Dpm0755 target/release/uke-keyboard-dictation %{buildroot}%{_libexecdir}/uke-keyboard-dictation
for model in config.json tokenizer.json model.gguf model-tr.gguf melfilters.bytes; do
    install -Dpm0644 "dictation/$model" "%{buildroot}%{_datadir}/%{name}/dictation/$model"
done
install -Dpm0755 target/settings/uke-keyboard-settings %{buildroot}%{_bindir}/uke-keyboard-settings
install -Dpm0644 packaging/org.uke.KeyboardSettings.desktop %{buildroot}%{_datadir}/applications/org.uke.KeyboardSettings.desktop
install -Dpm0644 packaging/org.uke.KeyboardSettings.service %{buildroot}%{_datadir}/dbus-1/services/org.uke.KeyboardSettings.service
install -Dpm0644 qml/Motion.js %{buildroot}%{_datadir}/%{name}/Motion.js
install -Dpm0644 qml/Preferences.js %{buildroot}%{_datadir}/%{name}/Preferences.js
install -Dpm0644 qml/KeyboardPanel.qml %{buildroot}%{_datadir}/%{name}/KeyboardPanel.qml
install -Dpm0644 qml/LockGeometry.js %{buildroot}%{_datadir}/%{name}/LockGeometry.js
install -pm0644 qml/{ActionEditor,DesktopSettings,TabletFeedback,MediaStrip,KeyPreview,DockSlide,FrameMotion,KeyboardExtras,CharacterChoices,KeyboardPopup,KeyboardSettings,DesktopActions,SettingsSlider,SettingsSwitch,NormalKey,PanelKey,KeyboardIcon}.qml %{buildroot}%{_datadir}/%{name}/
install -Dpm0644 qml/GridSearch.qml %{buildroot}%{_datadir}/%{name}/GridSearch.qml
install -Dpm0644 qml/EffectKeyboardSurface.qml %{buildroot}%{_datadir}/%{name}/EffectKeyboardSurface.qml
install -Dpm0644 qml/BackgroundBlur.qml %{buildroot}%{_datadir}/%{name}/BackgroundBlur.qml
install -Dpm0644 qml/FloatingKeyboard.qml %{buildroot}%{_datadir}/%{name}/FloatingKeyboard.qml
install -pm0644 qml/Status{Group,Wifi,Bluetooth,Audio}.qml %{buildroot}%{_datadir}/%{name}/
install -Dpm0644 qml/StaticKeyboard.qml %{buildroot}%{_datadir}/%{name}/StaticKeyboard.qml
install -Dpm0644 qml/DesktopLocks.qml %{buildroot}%{_datadir}/%{name}/DesktopLocks.qml
install -Dpm0644 qml/DesktopDeck.qml %{buildroot}%{_datadir}/%{name}/DesktopDeck.qml
install -Dpm0644 qml/DesktopTouchpad.qml %{buildroot}%{_datadir}/%{name}/DesktopTouchpad.qml
install -Dpm0644 qml/DesktopKey.qml %{buildroot}%{_datadir}/%{name}/DesktopKey.qml
install -Dpm0644 qml/LanguagePicker.qml %{buildroot}%{_datadir}/%{name}/LanguagePicker.qml
install -Dpm0644 qml/ClipboardKeys.qml %{buildroot}%{_datadir}/%{name}/ClipboardKeys.qml
install -Dpm0644 qml/ClipboardGallery.qml %{buildroot}%{_datadir}/%{name}/ClipboardGallery.qml
install -Dpm0644 qml/ClipboardPicker.qml %{buildroot}%{_datadir}/%{name}/ClipboardPicker.qml
install -Dpm0644 qml/ClipboardShare.qml %{buildroot}%{_datadir}/%{name}/ClipboardShare.qml
install -Dpm0644 qml/GamepadNavigation.qml %{buildroot}%{_datadir}/%{name}/GamepadNavigation.qml
install -Dpm0644 qml/PlasmaPreferences.qml %{buildroot}%{_datadir}/%{name}/PlasmaPreferences.qml
install -Dpm0644 qml/KeyFeedback.qml %{buildroot}%{_datadir}/%{name}/KeyFeedback.qml
cp -r qml/plasma-style %{buildroot}%{_datadir}/%{name}/
install -d %{buildroot}%{_datadir}/%{name}/icons
install -pm0644 qml/icons/*.svg %{buildroot}%{_datadir}/%{name}/icons/
sox -D -n -c 1 -r 16000 -b 16 %{buildroot}%{_datadir}/%{name}/key-feedback.wav \
    synth 0.024 sine 930 fade 0.002 0.024 0.019 vol 0.09
install -Dpm0644 qml/GlideGesture.qml %{buildroot}%{_datadir}/%{name}/GlideGesture.qml
install -Dpm0644 qml/GlideChoices.qml %{buildroot}%{_datadir}/%{name}/GlideChoices.qml
install -Dpm0644 qml/TouchSuggestions.qml %{buildroot}%{_datadir}/%{name}/TouchSuggestions.qml
install -Dpm0644 qml/VoiceButton.qml %{buildroot}%{_datadir}/%{name}/VoiceButton.qml
install -Dpm0644 qml/SuggestionBar.qml %{buildroot}%{_datadir}/%{name}/SuggestionBar.qml
install -pm0644 qml/EmojiView.qml qml/EmojiPane.qml qml/EmojiLayout.qml qml/EmojiCatalog.qml %{buildroot}%{_datadir}/%{name}/
bash packaging/compile-qml.sh %{buildroot}%{_datadir}/%{name}
bash packaging/install-layouts.sh %{buildroot}%{_datadir}/%{name}/layouts
install -Dpm0644 packaging/org.uke.PlasmaKeyboardRust.desktop \
    %{buildroot}%{_datadir}/applications/org.uke.PlasmaKeyboardRust.desktop
install -Dpm0644 packaging/org.uke.PlasmaKeyboardRust.Floating.desktop \
    %{buildroot}%{_datadir}/applications/org.uke.PlasmaKeyboardRust.Floating.desktop
install -Dpm0644 packaging/org.uke.PlasmaKeyboardRust.DesktopMode.desktop \
    %{buildroot}%{_datadir}/applications/org.uke.PlasmaKeyboardRust.DesktopMode.desktop

%check
bash tests/empty-seat.sh
test -s %{buildroot}%{_datadir}/%{name}/KeyboardPanel.qmlc
test -s %{buildroot}%{_datadir}/%{name}/Motion.jsc
grep -Fx "ExecStart=%{_bindir}/kwin_wayland --no-lockscreen --no-global-shortcuts --no-kactivities --inputmethod %{_bindir}/%{name} --locale1" %{buildroot}%{_prefix}/lib/systemd/user/plasma-login-kwin_wayland.service.d/50-uke-keyboard.conf
g++ -fPIC -std=c++20 -Isrc tests/shortcut-contacts.cpp -o target/test-shortcut-contacts $(pkg-config --cflags --libs Qt6Core)
target/test-shortcut-contacts
# Check both installed KWin plugins after RPM post-processing.
for plugin in uke_static_pointer uke_effect_keyboard; do
    report="target/$plugin.elf"
    LC_ALL=C readelf -W -l -d "%{buildroot}%{_qt6_plugindir}/kwin/plugins/$plugin.so" > "$report"
    grep -Eq '^[[:space:]]*GNU_RELRO[[:space:]]' "$report"
    grep -Eq '^[[:space:]]*GNU_STACK[[:space:]].*[[:space:]]RW[[:space:]]' "$report"
    grep -Eq '\(BIND_NOW\)|\((FLAGS|FLAGS_1)\).*[[:space:]](BIND_NOW|NOW)([[:space:]]|$)' "$report"
    echo "Checked KWin plugin $plugin"
done
# The input filter must leave client scheduling to the kernel.
nm -D --undefined-only target/kwin-extension/uke_effect_keyboard.so > target/effect-imports
if grep -E ' (sched_setattr|sched_setscheduler|sched_setaffinity|setpriority)(@|$)' target/effect-imports; then
    exit 1
fi
grep -A5 "^    InputTarget {" qml/KeyboardPanel.qml | grep -Fx "        parent: panel.hostWindow.contentItem"
qt_gui="$(pkg-config --variable=includedir Qt6Gui)/QtGui/$(pkg-config --modversion Qt6Gui)/QtGui"
g++ -fPIC -std=c++20 -Isrc -I"$qt_gui" tests/key-contacts.cpp -o target/test-key-contacts $(pkg-config --cflags --libs Qt6Quick Qt6Test)
echo '{"screens":[{"name":"DP-1","width":2648,"height":1490,"dpr":2}]}' >target/panel-screen.json
echo '{"screens":[{"name":"DSI-1","width":1208,"height":806,"dpr":2},{"name":"DP-1","x":1208,"y":0,"width":2648,"height":1490,"dpr":2}]}' >target/panel-dual.json
for scale in 1 1.25 1.45 1.5 2 2.25 2.5 2.65; do
    for output in DSI-1 DP-1; do
        QT_QPA_PLATFORM="offscreen:configfile=$PWD/target/panel-dual.json" QT_QUICK_BACKEND=software QT_SCALE_FACTOR="$scale" UKE_TEST_OUTPUT="$output" UKE_TEST_LEASE=1 target/test-key-contacts
    done
    QT_QPA_PLATFORM="offscreen:configfile=$PWD/target/panel-screen.json" QT_QUICK_BACKEND=software QT_SCALE_FACTOR="$scale" UKE_TEST_LEASE=1 target/test-key-contacts
    QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_SCALE_FACTOR="$scale" target/test-key-contacts
done
export CARGO_PROFILE_RELEASE_DEBUG=line-tables-only
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-Clink-arg=-fuse-ld=lld"
cargo test --release --frozen --features qt-panel --all-targets
cargo test -j2 --release --frozen --features dictation --bin uke-keyboard-dictation
bash packaging/verify-dictation.sh target/release/uke-keyboard-dictation dictation
test "$(target/release/%{name} --version)" = "%{name} %{version}"
test "$(target/settings/uke-keyboard-settings --version)" = "uke-keyboard-settings %{version}"
desktop-file-validate %{buildroot}%{_datadir}/applications/org.uke.KeyboardSettings.desktop
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_QUICK_CONTROLS_STYLE=Basic \
    "$(qtpaths6 --query QT_INSTALL_BINS)/qmltestrunner" -input tests/qml/tst_KeyboardSettings.qml
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software "$(qtpaths6 --query QT_INSTALL_BINS)/qmltestrunner" -input tests/qml/tst_Motion.qml
# Check output changes, the dock blur boundary and the mode popup with a mock panel.
(
    export QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_QUICK_CONTROLS_STYLE=Basic
    export QT_IM_MODULE=qtvirtualkeyboard QT_VIRTUALKEYBOARD_LAYOUT_PATH="%{buildroot}%{_datadir}/%{name}/layouts"
    export QML_IMPORT_PATH="$PWD/tests/qt-keyboard/import:$PWD/qml/plasma-style"
    export XDG_CONFIG_HOME="$PWD/target/test-config" XDG_CACHE_HOME="$PWD/target/test-cache"
    runner="$(qtpaths6 --query QT_INSTALL_BINS)/qmltestrunner"
    timeout 30 "$runner" -input tests/qt-keyboard/tst_recreate.qml DockRecovery::test_slide_follows_output
    timeout 30 "$runner" -input tests/qt-keyboard/tst_normal.qml \
        NormalKeyboard::test_static_action_uses_symbolic_icon NormalKeyboard::test_blur_during_dock_slide
)
desktop-file-validate %{buildroot}%{_datadir}/applications/org.uke.PlasmaKeyboardRust.desktop
desktop-file-validate %{buildroot}%{_datadir}/applications/org.uke.PlasmaKeyboardRust.Floating.desktop
desktop-file-validate %{buildroot}%{_datadir}/applications/org.uke.PlasmaKeyboardRust.DesktopMode.desktop
layouts=%{buildroot}%{_datadir}/%{name}/layouts
test "$(readlink "$layouts/tr_TR")" = /usr/share/plasma/keyboard/layouts/tr_TR
test -r "$layouts/tr_TR@f/main.qml"
test -r "$layouts/tr_TR@f/symbols.fallback"
for component in EmojiView EmojiPane EmojiLayout EmojiCatalog; do
    test -s "%{buildroot}%{_datadir}/%{name}/$component.qml"
done
test -s "%{buildroot}%{_datadir}/%{name}/icons/emoji-grid.svg"

%files
%{_prefix}/lib/systemd/user/plasma-login-kwin_wayland.service.d/
%{_prefix}/lib/udev/rules.d/72-uke-keyboard-mouse.rules
%license LICENSE dictation/LICENSE-Apache-2.0 protocols/COPYING.LGPL-2.1 protocols/COPYING.MIT-CMU src/static_laptop/kwin/COPYING qml/icons/TUX-LICENSE
%{_bindir}/%{name}
%{_bindir}/uke-keyboard-settings
%{_datadir}/applications/org.uke.KeyboardSettings.desktop
%{_datadir}/dbus-1/services/org.uke.KeyboardSettings.service
%{_datadir}/%{name}/*.qmlc
%{_datadir}/%{name}/*.jsc
%{_datadir}/%{name}/Motion.js
%{_datadir}/%{name}/Preferences.js
%{_qt6_plugindir}/kwin/plugins/uke_static_pointer.so
%{_qt6_plugindir}/kwin/plugins/uke_effect_keyboard.so
%dir %{_datadir}/%{name}
%{_datadir}/%{name}/*.qml
%{_datadir}/%{name}/i18n/
%{_datadir}/%{name}/LockGeometry.js
%{_datadir}/%{name}/icons/
%{_datadir}/%{name}/plasma-style/
%{_datadir}/%{name}/key-feedback.wav
%{_datadir}/%{name}/layouts/
%{_datadir}/applications/org.uke.PlasmaKeyboardRust.desktop
%{_datadir}/applications/org.uke.PlasmaKeyboardRust.Floating.desktop
%{_datadir}/applications/org.uke.PlasmaKeyboardRust.DesktopMode.desktop

%files dictation
%license dictation/LICENSE dictation/LICENSE-Apache-2.0 dictation/NOTICE
%{_libexecdir}/uke-keyboard-dictation
%{_datadir}/%{name}/dictation/

%changelog
* Mon Dec 28 2026 Uke Maintainers - 6.38.7-1
- Stop unclaimed touch motion and release events at the lock and desktop forwarding boundaries.

* Mon Dec 28 2026 Uke Maintainers - 6.38.6-1
- Avoid invalid blur framebuffers while the dock slides in and out.
- Test the last visible rows and restore blur when the keyboard returns.

* Mon Dec 28 2026 Uke Maintainers - 6.38.5-1
- Apply Fedora compiler and linker hardening to both KWin plugins.
- Verify immediate binding, RELRO and non-executable stacks in the installed plugins.

* Mon Dec 28 2026 Uke Maintainers - 6.38.4-1
- Use the symbolic touchpad icon for the static keyboard action when available.
- Skip loading the icon while the action is hidden.

* Mon Dec 28 2026 Uke Maintainers - 6.38.3-1
- Follow the active display refresh rate during keyboard transitions.
- Keep the move handle stable after resizing the floating keyboard.

* Sun Dec 27 2026 Uke Maintainers - 6.38.2-1
- Resize floating keys and the frame live from each edge without a scaled snapshot.

* Sun Dec 27 2026 Uke Maintainers - 6.38.1-1
- Keep the first finger in control while moving or resizing with a second contact.

* Sun Dec 27 2026 Uke Maintainers - 6.38.0-1
- Open Uke Keyboard Settings from the launcher or keyboard in a separate window.
- Share preferences across modes and retain live tablet controls in static mode.
- Adapt shared key edges to local taps and optional SAR grip profiles on Uke.
- Separate two-thumb typing from continuous swipes.
- Follow rounded turns and preserve direction changes on long glide paths.
- Recognize loops for double letters, filter jitter and use SIMD for path matching.
- Use Bayesian touch estimates and predict the next dock or floating animation frame.
- Share a mapped compressed dictionary and cache frequent initial letters on demand.
- Configure vertical cursor movement on Space and word deletion on Backspace.
- Precompile the panel, release idle caches and align animations with the display.
- Load optional tools on demand and reduce memory use on PCs and at login.
- Allocate full-size dock buffers on first use and release them after hiding.
- Track floating drags and preview edge or corner resizing with Done and Cancel.
- Move the keyboard live and reverse at screen edges without sticking or typing.
- Deliver steady floating letter taps on release while filtering broken contacts.
- Animate floating windows, update glide segments and unload idle key layouts.

* Sun Dec 27 2026 Uke Maintainers - 6.37.10-1
- Keep Tab and Clipboard at letter width in generated Turkish F rows.

* Sun Dec 27 2026 Uke Maintainers - 6.37.9-1
- Slide the keyboard into view on the first lock screen tap and out on dismissal.
- Size Tab and Clipboard like the other keys in their row.

* Sun Dec 27 2026 Uke Maintainers - 6.37.8-1
- Retain only the latest queued suggestion and drop waiting text when suggestions close.
- Reuse the spelling worker and release idle dictionaries outside the input thread.

* Fri Dec 25 2026 Uke Maintainers - 6.37.7-1
- Retry failed seat and posture connections on a new static keyboard request.

* Tue Dec 22 2026 Uke Maintainers - 6.37.6-1
- Avoid duplicate touch hit tests and remove application scheduling hints.

* Tue Dec 22 2026 Uke Maintainers - 6.37.5-1
- Keep the existing short scroll hint when repaints repeatedly fall behind.

* Tue Dec 22 2026 Uke Maintainers - 6.37.4-1
- Reduce the System Settings hint after release and skip redundant touch and panel work.

* Tue Dec 22 2026 Uke Maintainers - 6.37.3-1
- Keep the System Settings scroll hint active through short kinetic repaints.

* Tue Dec 22 2026 Uke Maintainers - 6.37.2-1
- Reduce pauses during vertical touch scrolling in Plasma System Settings.

* Mon Dec 21 2026 Uke Maintainers - 6.37.1-1
- Return spelling dictionary memory to the system after a typing pause.

* Mon Dec 21 2026 Uke Maintainers - 6.37.0-1
- Predict the next word locally, space accepted suggestions and animate fixed-width slots.
- Stabilize text rendering while typing.

* Mon Dec 21 2026 Uke Maintainers - 6.36.1-1
- Restore static panel on activity, select Uke at Plasma Login and slide out on focus loss.

* Mon Dec 21 2026 Uke Maintainers - 6.36.0-1
- Offer optional on-device word completion and Hunspell spelling suggestions for touch typing.

* Mon Dec 21 2026 Uke Maintainers - 6.35.3-1
- Keep extra fingers in a workspace gesture from reaching the focused application.

* Mon Dec 21 2026 Uke Maintainers - 6.35.2-1
- Stabilize dock height, symbol layout and slide blur, correct Backspace and update defaults.

* Mon Dec 21 2026 Uke Maintainers - 6.35.1-1
- Keep key symbols distinct when an icon theme provides only a generic keyboard.

* Mon Dec 21 2026 Uke Maintainers - 6.35.0-1
- Reopen the dock on new editor focus, follow the icon theme and show Tab and Ctrl in terminals.

* Mon Dec 21 2026 Uke Maintainers - 6.34.4-1
- Map relayed key contacts using the output containing each point.
- Check the two-screen layout with either output as the panel screen.

* Sun Dec 20 2026 Uke Maintainers - 6.34.3-1
- Keep the input target on the keyboard window when leasing the touch deck.
- Accept all standard cancel shortcuts in the static keyboard dialog.

* Sun Dec 20 2026 Uke Maintainers - 6.34.2-1
- Keep static keyboard touches aligned when the external display is scaled.

* Fri Dec 18 2026 Uke Maintainers - 6.34.1-1
- Allow confirmed manual use of the internal keyboard panel in new Plasma sessions.
* Thu Dec 17 2026 Uke Maintainers - 6.34.0-1
- Accept a guarded request for the tablet keyboard from Plasma quick settings.

* Tue Dec 15 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.33.0-1
- Use a downward swipe in the locked keyboard and PIN pad.
- Preserve reopening after an unsuccessful dismissal.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.32.1-1
- Show quick emoji before loading categories and reclaim free pages after hiding.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.32.0-1
- Share selected clipboard text with a paired KDE Connect device after confirmation.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.31.6-1
- Align the keyboard with fullscreen applications and restore the desktop panel margins on exit.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.31.5-1
- Cancel word swipes when the editor replaces text or the selection changes.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.31.4-1
- Limit unused allocator arenas and avoid repeated work on text updates.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.31.3-1
- Deliver a single key per mouse click when the glide handler is active.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.31.2-1
- Fix key taps and holds at fractional Wayland display scales. Avoid reserving full height before the first slide frame.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.31.1-1
- Keep window clearance and blur in sync with dock travel. Make the privacy icon passive and protect field transitions.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.31.0-1
- Preserve dictionary spelling for names and abbreviations in suggestions and glide typing.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.30.0-1
- Add optional clipboard history cleanup after inactivity and keep keyboard pins.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.29.3-1
- Allow a longer recovery gap only after repeated brief contact interruptions.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.29.2-1
- Keep the hinted character selected on a stationary long press until a drag begins.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.29.1-1
- Prevent repeated key events during brief contact loss while typing with two fingers.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.29.0-1
- Restore touch activation after a KRunner click and route Grid search to Overview.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.28.1-1
- Drain queued touch packets before finalizing overdue key timers.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.28.0-1
- Resolve ambiguous key boundaries from initial contact motion and keep adjacent taps distinct.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.27.1-1
- Keep brief touch dropouts within one key press and sound.
- Remove duplicate digits on the symbol page and detach stale key bindings.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.27.0-1
- Adapt the static touchpad to mice and typing keyboards and remember manual exit until unplug.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.26.0-1
- Integrate static input, theme, feedback, panel protection and media settings.
- Hide the static dismiss key and remove the unused candidate background.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.25.0-1
- Select supported static refresh rates and customize Fn and side buttons.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.24.0-1
- Keep a single pointer grab during tap-and-drag and stabilize border resizing.
- Move Fn, fit the touchpad beside shortcuts and add adjustable key labels.
- Use a native static prompt, right-side settings drawer and Qt PO catalogs.
- Add optional network, Bluetooth and audio indicators with on-demand controls.
- Scope panel brightness and 120 Hz drawer transitions to the DSI lease.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.23.0-1
- Render the dedicated keyboard into shared display buffers on compatible GPUs.
- Add an offscreen DMA-BUF diagnostic and retain the readback fallback.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.22.0-1
- Use a compact dictionary for completions and glide typing.
- Release inactive dictionaries on language changes, lock and memory pressure.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.21.0-1
- Indicate private fields and allow private typing for the current text input.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.20.3-1
- Respect the Plasma touch-only setting during lock screen recovery.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.20.2-1
- Protect login fields and keep the password prompt visible on compact greeter screens.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.20.1-1
- Restore keyboard tools when the desktop confirms an unlocked session after a delay.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.20.0-1
- Preview images on demand in clipboard history and tap to enlarge.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.19.0-1
- Search clipboard history with touch keys and preview HEX and RGB colors.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.18.1-1
- Load auxiliary menus and the hardware keyboard bar only when needed.
- Align emoji placeholders, preserve hints on reconnect and handle drags during entry.

* Sun Dec 13 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.18.0-1
- Load Plasma emoji categories on demand in both the keyboard and the suggestion bar.
- Keep quick access available on minimal desktops and release the picker on close.

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.17.1-1
- Keep the keyboard available while the display returns after leaving static mode.

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.17.0-1
- Expand the key preview into a character picker on hold.
- Keep the hinted character close to the pressed key and support sliding to select.
- Align the number row, Tab, Ctrl and Alt with the standard layout.
- Remember the optional numeric keypad on the lock screen.

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.16.0-1
- Animate Breeze key previews and keep the top row inside the panel
- Offer a drag handle with animated opening and dismissal
- Preserve the second tap on overlapping two-thumb presses

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.15.1-1
- Remap the hardware keyboard suggestion bar after a collapsed panel

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.15.0-1
- Keep combined mouse controls out of physical keyboard detection
- Add ISO and ANSI PC layouts, optional number pad and lock indicators
- Show editing and desktop shortcut hints while holding Ctrl or Super

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.14.0-1
- Power down the leased panel with the external output
- Cache a blurred Plasma wallpaper and align touch layout rows
- Support stationary hold to drag and scale multi-finger swipes on shallow pads

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.13.0-1
- Keep tablet mode with Bluetooth mouse shortcuts and respect manual dismissal
- Ask before dedicating the touch display and wait for a stable tilt on exit
- Add Fn media actions, Tux and a wider keyboard height range

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.12.0-1
- Swipe left from Backspace to preview words for deletion and slide back to cancel.
- Drag from Shift to type one uppercase letter on the touch layout.

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.11.4-1
- Restore lock screen geometry after leaving the static or floating keyboard.
- Respect manual dismissal when the greeter renews its input context.

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.11.3-1
- Wait for compositor panel removal before returning the tablet to the desktop.
- Preserve touchpad motion between frames and apply the panel policy to a running keyboard.

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.11.2-1
- Keep the Plasma keyboard palette and logical dimensions on the dedicated display.
- Size the hidden Qt scene before rendering and ignore withdrawn display entries.

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.11.1-1
- Fit the locked keyboard below the password field and reuse a mapped panel after focus returns.

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.11.0-1
- Add reversible keyboard and touchpad placement, side controls and a draggable divider.
- Preserve fractional motion, add drag lock and edge motion, and fix ISO Enter spacing.

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.10.0-1
- Support an opt-in DSI lease for the static keyboard on Senemos.

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.9.1-1
- Persist keyboard switches toggled with assistive technology.

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.9.0-1
- Add an optional Tab key next to Space on the normal keyboard.
- Keep the KWin ABI check separate from the keyboard version.

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.8.4.32-1
- Share one touch layout across dock, floating and tablet hosts.
- Add split typing, adjustable sizes, a clipboard drawer and sliding key choices.
- Respect panel work areas, fix single Shift and improve pointer dragging.

* Sat Dec 12 2026 MCC45TR <75160848+MCC45TR@users.noreply.github.com> - 6.8.4.30-1
- Present the dock inside Overview and Present Windows and route its input to the active search field.

* Sat Dec 12 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.29-1
- Add optional arrows, modifiers, numbers, Home, End, and alternate hints.
- Move dock actions to the Hide key and add opacity controls for blur.
- Add Space cursor dragging and highlight the glide path above the keys.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.28-1
- Add touchpad pointer acceleration and three-finger middle click.
- Put keyboard mode choices on the Hide key and compact the PC arrow cluster.
- Renew the dock and input context when entering the lock screen.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.25-1
- Recover an unmapped lock screen keyboard on the next input context update.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.24-1
- Restore the tablet layout when an external display disconnects in static mode.
- Preserve display properties changed while static mode was active.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.23-1
- Add an optional translucent keyboard backdrop with KWin background blur.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.22-1
- Add a tablet keyboard and touchpad mode for an external display.
- Restore the prior display and window layout when leaving the mode.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.21-1
- Shorten the padded audio context and allow up to four inference threads.
- Make the dictation attribution notice readable after installation.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.20-1
- Add optional offline dictation to the docked and floating keyboards.
- End microphone capture when the active editor or local session changes.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.19-1
- Fit the compact keyboard on every possible lock-screen output.
- Keep floating and PC keyboard controls hidden on the lock screen.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.18-1
- Recognize words from touch paths on the docked and floating keyboards.
- Show alternative words and bind correction to the active text field.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.17-1
- Fit the dock to KWin's destination output when screen sizes differ.
- Support gamepad navigation during an active local keyboard session.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.15-1
- Pin and unpin clipboard text across restarts and clear recent Plasma history.
- Keep the startup surface small until the keyboard state is ready.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.14-1
- Open recent Plasma clipboard text from the docked and floating keyboards.
- Bind clipboard selection to the active ordinary editor and close it on lock or focus changes.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.13-1
- Preserve editor state queries and input delivery during brief contention with the panel worker.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.12-1
- Keep the touchpad buttons at their intended height so the pad retains a usable touch area.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.11-1
- Add mouse activation and a touchpad when using a single mirrored desktop without a physical keyboard.
- Preserve the Plasma input preference and release the touchpad when mirroring ends.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.10-1
- Use the Uke Control touchpad service for native pinch, rotation and multi-finger swipes when available.
- Keep the PC touchpad's basic pointer controls available while the gesture connection recovers.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.9-1
- Add the floating PC keyboard and touchpad with separately saved placement.
- Follow the active Plasma keymap and send native modifier chords, pointer motion, buttons and two-finger scrolling.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.8-1
- Add a manually opened floating keyboard with move and resize controls.
- Restore the docked panel without changing the focused text client.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.7-1
- Unmap the physical keyboard tools as soon as a sensitive editor takes focus.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.6-1
- Show a compact dictionary completion and emoji bar with a physical keyboard.
- Keep the tools out of sensitive editors and follow keyboard hotplug.

* Fri Dec 11 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.5-1
- Synchronize keyboard language choices with matching Plasma keyboard layouts.
- Distinguish Turkish Q and F using the configured XKB variants.

* Thu Dec 10 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.4-1
- Open the panel on first focus when KWin allows the triggering input.
- Send late activation requests from an idle Rust D-Bus worker.

* Thu Dec 10 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.3-1
- Add Turkish F and label both Turkish layouts in the keyboard language menu.

* Thu Dec 10 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.2-1
- Use LLVM lld for the Fedora ARM64 CXX-Qt link.

* Thu Dec 10 2026 MCC45TR <mcc45tr@users.noreply.github.com> - 6.8.4.1-1
- Package the first Rust and Qt Quick provider for device testing.
