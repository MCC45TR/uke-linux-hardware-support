Name:           kstage
Version:        2.22.1
Release:        1%{?dist}
Summary:        Window groups and live previews for Plasma Wayland
License:        MIT AND LGPL-2.1-only
URL:            https://github.com/MCC45TR/uke-linux-hardware-support
Source0:        %{name}-%{version}.tar.gz
ExclusiveArch:  x86_64 aarch64

BuildRequires:  cmake
BuildRequires:  gcc-c++
BuildRequires:  rust
BuildRequires:  kwin-devel >= 6.8.4
BuildRequires:  rust-std-static
BuildRequires:  cmake(Qt6Qml)
BuildRequires:  cmake(Qt6Widgets)
BuildRequires:  cmake(Qt6Test)
BuildRequires:  cmake(Qt6DBus)
BuildRequires:  cmake(KF6Config) >= 6.33
BuildRequires:  qt6-qtdeclarative-devel
BuildRequires:  cmake(KF6KCMUtils) >= 6.33
BuildRequires:  cmake(KF6CoreAddons)
BuildRequires:  cmake(KF6StatusNotifierItem)
BuildRequires:  cmake(KF6Service)
BuildRequires:  cmake(LayerShellQt)
Provides:       uke-stage = %{version}-%{release}
Provides:       uke-stage%{?_isa} = %{version}-%{release}
Obsoletes:      uke-stage < 2.5.0
Requires:       kwin >= 6.8.4
Requires:       kf6-kcmutils
Requires:       kf6-kirigami
Requires:       qt6-qtdeclarative
Requires:       kde-cli-tools

%description
KStage groups windows on each Plasma desktop and display. A KWin
effect draws live previews, a companion effect animates switches, and
a native configuration module provides settings inside Desktop Effects.

%prep
%autosetup

%build
%cmake -DBUILD_TESTING=ON
%cmake_build

%install
%cmake_install

%check
%ctest
test -f %{buildroot}%{_libdir}/qt6/plugins/kwin/effects/configs/kwin_ukestage_config.so
for f in stage/contents/ui/*.qml; do
    %{_libdir}/qt6/libexec/qmlcachegen -o "%{_vpath_builddir}/$(basename "$f")c" "$f"
done

%files
%license LICENSE src/kwin-compat/LGPL-2.1-only.txt
%doc README.md
%{_libdir}/qt6/plugins/kwin/effects/configs/kwin_ukestage_config.so
%{_libexecdir}/kstage-drop-target
%{_libdir}/qt6/qml/org/uke
%{_datadir}/kwin/effects/ukestage
%{_datadir}/kwin/effects/ukestageflow

%changelog
* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.22.1-1
- Place windows and reveal the strip in place when turning KStage on or off.

* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.22.0-1
- Interpolate window perspective along curved Stage transitions in both directions.
- Pack expanded previews by their actual shape and add stepped corner rounding.

* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.21.0-1
- Remove preview backplates, adapt spacing to window proportions, and smooth window handoffs.
- Make the add button optional and keep it upright across perspective modes.

* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.20.0-1
- Align previews on a common display perspective with responsive spacing and isolated hover and touch.
- Move the separate-window action to the strip and add stepped animation speed.

* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.19.1-1
- Keep the active KDE System Settings window visible on systems using the kdesystemsettings desktop ID.

* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.19.0-1
- Start open windows in separate Stages and keep the active KDE Settings window visible during effect activation.
- Clarify the on and off actions in the Plasma system tray.

* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.18.2-1
- Transfer complete preview rows to Qt and reuse the saved-order key for each scope.

* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.18.1-1
- Use the Plasma focus color for attention outlines so custom accents match the window frame.

* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.18.0-1
- Outline windows and their Stage previews in the Plasma accent color when they request attention.

* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.17.0-1
- Compare two Stages temporarily, cycle their windows and split grouped windows into separate Stages.
- Show display positions and identify the current display in All Stages.

* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.16.0-1
- Restore Stages after a canceled file drag.
- Keep pinned windows visible and move Stages as groups across display changes.

* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.15.0-1
- Restore Stage focus and stacking, follow Plasma motion and tablet settings, and keep groups accessible when outputs change.

* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.14.0-1
- Add workspace filters, an application window picker and panel drops.

* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.13.1-1
- Reuse window-pile storage and compute animation origins only during window restores.

* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.13.0-1
- Open All Stages and the KStage settings module from the Plasma system tray.
- Release window observers while grouping is paused or the screen is locked.

* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.12.3-1
- Reuse unchanged overview cards and keep the current drag target stable.

* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.12.2-1
- Keep the preview strip in one perspective when hovering a card.

* Mon Dec 14 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.12.1-1
- Reduce grouping work and release preview card objects once the strip is hidden.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.12.0-1
- Add strip alignment, an optional centered add button and session version status.
- Keep minimize destinations available before the strip maps, cancel interrupted drops and load visible thumbnails on demand.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.11.0-1
- Expand previews on file drag and offer a system tray switch for window grouping.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.10.0-1
- Use a shared perspective for preview cards by default and retain individual tilt and flat modes.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.9.1-1
- Fit the strip inside the work area and follow visible panel geometry.
- Keep the horizontal Set aside control upright and after the previews.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.9.0-1
- Open a Stage while dragging files onto its card.
- Show windows from every display in an overview and move them between Stages.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.8.1-1
- Restore the saved frame when reopening a window from its new Stage.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.8.0-1
- Drop desktop windows into a new Stage or onto an existing group.
- Offer selectable easing curves, compact idle badges and optional tiling with +.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.7.0-1
- Group a window or a preview by holding it over another preview.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.6.0-1
- Add display and edge selection, aligned live previews, hover layouts and optional icons.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.5.1-1
- Keep the effect loadable across KConfig upgrades in a running Plasma session.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.5.0-1
- Rename Uke Stage to KStage and add an animation speed slider.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.4.0-1
- Link live card drags, scrolling, window motion and layout changes.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.3.1-1
- Load the card ordering interface separately from cached older KWin models.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.3.0-1
- Add touch scrolling, manual card order, hover alignment and window actions.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.2.0-1
- Animate the strip, add spacing and angle controls, avoid popups and group window drops on cards.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.1.0-1
- Add a ten-step preview slider, fixed perspective and touch controls.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.0.1-1
- Keep Set aside visible after joining the last two windows.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 2.0.0-1
- Replace the application launcher and executable with the Desktop Effects configuration module.
- Add a control to set aside a whole window group.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 1.2.0-1
- Present Uke Stage as a KWin desktop effect with flat or angled live previews.
- Add a button to join and arrange windows side by side.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 1.1.0-1
- Leave shortcuts unassigned and add preview sizing and group controls.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 1.0.1-1
- Notify KWin when changing the active minimize effect.

* Sun Dec 13 2026 MCC45TR <MCC45TR@users.noreply.github.com> - 1.0.0-1
- Add desktop and display window groups, previews, settings and a minimize effect.
