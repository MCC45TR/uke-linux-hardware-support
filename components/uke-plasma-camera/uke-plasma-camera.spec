%global upstream_name plasma-camera
%global upstream_version 26.11.90
%global upstream_release 1
%global upstream_sha512 6f887b791b605a6abaa64cd0bd9c37278f9617c2755bbb734e5cc1963476c95882b4e47670ddaf7fd9c45d2cde1885afcd7e06e6f53c3c0f26d63c44aa126c9d

Name:          uke-plasma-camera
Version:       1.41.4
Release:       1%{?dist}
License:       BSD-3-Clause AND GPL-2.0-or-later AND CC0-1.0 AND GPL-3.0-or-later AND (GPL-2.0-only WITH Linux-syscall-note)
Summary:       Plasma Camera with Uke framing, exposure, and focus controls
URL:           https://github.com/MCC45TR/uke-plasma-camera

Source0:       https://src.fedoraproject.org/repo/pkgs/%{upstream_name}/%{upstream_name}-%{upstream_version}.tar.xz/sha512/%{upstream_sha512}/%{upstream_name}-%{upstream_version}.tar.xz

Patch1:        0001-follow-viewfinder-output-orientation.patch
Patch2:        0002-label-cameras-by-location.patch
Patch3:        0003-focus-at-the-tapped-position.patch
Patch4:        0004-report-the-uke-package-version.patch
Patch5:        0005-add-pro-controls-and-photo-quality.patch
Patch6:        0006-keep-pro-and-photo-quality-dialogs-open.patch
Patch7:        0007-add-pro-viewfinder-and-camera-controls.patch
Patch8:        0008-lock-rear-focus-at-the-tapped-point.patch
Patch9:        0009-shorten-rear-focus-through-frame-timing-and-peak-fit.patch
Patch10:       0010-use-sparse-lens-measurements-for-touch-focus.patch
Patch11:       0011-add-front-framing-and-exposure-presets.patch
Patch12:       0012-add-direct-pro-controls-and-faster-rear-focus.patch
Patch13:       0013-add-camera-flash-and-pinch-zoom.patch
Patch14:       0014-release-camera-light-on-process-shutdown.patch
Patch15:       0015-add-exposure-framing-and-capture-modes.patch
Patch16:       0016-sync-paused-recordings-and-sample-neutral-balance.patch
Patch17:       0017-scan-documents-and-list-v4l2-sensor-modes.patch
Patch18:       0018-fix-document-review-and-mode-dialog-layout.patch
Patch19:       0019-isolate-document-corner-drag.patch
Patch20:       0020-scan-qr-and-barcodes-from-the-viewfinder.patch
Patch21:       0021-review-the-latest-saved-capture.patch
Patch22:       0022-size-the-recent-capture-share-dialog.patch
Patch23:       0023-select-video-formats-and-measure-frame-rate.patch
Patch24:       0024-size-frame-rate-options-with-their-picker.patch
Patch25:       0025-illuminate-front-still-captures-with-the-display.patch
Patch26:       0026-size-the-selfie-light-to-the-active-screen.patch
Patch27:       0027-align-video-with-the-recording-audio-clock.patch
Patch28:       0028-follow-recorded-audio-sample-counts-through-pauses.patch
Patch29:       0029-initialize-the-recording-video-encoder-first.patch
Patch30:       0030-detect-document-corners-under-uneven-light.patch
Patch31:       0031-expose-sensor-anti-flicker-settings.patch
Patch32:       0032-add-managed-meeting-camera.patch
Patch33:       0033-add-actionable-qr-hdr-and-night.patch
Patch34:       0034-marshal-networkmanager-device-interface-as-qstring.patch
Patch35:       0035-keep-the-night-motion-rejection-regression.patch
Patch36:       0036-turn-mirrored-frames-against-the-display-rotation.patch
Patch37:       0037-recover-touch-focus-and-add-aspect-and-timer-controls.patch
Patch38:       0038-add-pip-slow-motion-and-panorama.patch
Patch39:       0039-add-breeze-icons-to-camera-controls.patch
Patch40:       0040-support-calibrated-front-gyro-rate.patch
Patch41:       0041-improve-automatic-still-processing.patch
Patch42:       0042-meter-rear-light-and-gray-card.patch
Patch43:       0043-add-rear-camera-optics.patch
Patch44:       0044-account-for-preview-delay.patch
Patch45:       0045-phase-guided-rear-focus.patch
Patch46:       0046-refine-phase-controls.patch
Patch47:       0047-accelerate-rear-exposure.patch
Patch48:       0048-bound-delayed-exposure.patch
Patch49:       0049-follow-recording-camera.patch
Patch50:       0050-guard-rear-reopen.patch
Patch51:       0051-meter-short-rear-start.patch
Patch52:       0052-remember-sensor-antiflicker.patch
Patch53:       0053-meter-sip1328-flicker.patch
Patch54:       0054-adapt-camera-controls.patch
Patch55:       0055-camera-roll-zoom-and-framing.patch
Patch56:       0056-responsive-camera-controls.patch
Patch57:       0057-camera-metering-and-control-strips.patch
Patch58:       0058-integrated-camera-menus.patch
Patch59:       0059-camera-motion-and-window.patch
Patch60:       0060-video-recording-output.patch
Patch61:       0061-kirigami-camera-surfaces-and-mode-strip.patch
Patch62:       0062-interruptible-mode-selection.patch
Patch63:       0063-integrated-camera-controls.patch
Patch64:       0064-window-actions-continuous-zoom.patch
Patch65:       0065-separate-display-frames.patch
Patch66:       0066-linear-zoom-capture-panel.patch
Patch67:       0067-binned-photo-preview.patch
Patch68:       0068-shutter-sound.patch
Patch69:       0069-camera-light-levels.patch
Patch70:       0070-pause-inactive-preview.patch
Patch71:       0071-assist-frame-timing.patch
Patch72:       0072-use-camera-logo.patch
Patch73:       0073-pace-preview-and-publish-photos.patch
Patch74:       0074-validate-capture-and-recording-lifecycle.patch

ExcludeArch:   s390x ppc64le
Provides:      %{upstream_name} = %{upstream_version}-%{upstream_release}%{?dist}
Conflicts:     %{upstream_name}
Requires:      kf6-purpose
Requires:      polkit
Requires:      sound-theme-freedesktop

BuildRequires: extra-cmake-modules
BuildRequires: gcc-c++
BuildRequires: kf6-rpm-macros
BuildRequires: desktop-file-utils
BuildRequires: libappstream-glib
BuildRequires: systemd-rpm-macros

BuildRequires: cmake(Qt6Core)
BuildRequires: cmake(Qt6Quick)
BuildRequires: cmake(Qt6Test)
BuildRequires: cmake(Qt6Gui)
BuildRequires: cmake(Qt6Svg)
BuildRequires: cmake(Qt6QuickControls2)
BuildRequires: cmake(Qt6Widgets)
BuildRequires: cmake(Qt6Sensors)
BuildRequires: cmake(Qt6Multimedia)
BuildRequires: cmake(Qt6Concurrent)
BuildRequires: cmake(Qt6DBus)
BuildRequires: /usr/bin/dbus-run-session
BuildRequires: opencv-devel
BuildRequires: cmake(ZXing) >= 2.2

BuildRequires: cmake(KF6Kirigami)
BuildRequires: cmake(KF6CoreAddons)
BuildRequires: cmake(KF6I18n)
BuildRequires: cmake(KF6Config)

BuildRequires: pkgconfig(libcamera) >= 0.8
BuildRequires: pkgconfig(exiv2)
BuildRequires: pkgconfig(wayland-client) >= 1.20
BuildRequires: pkgconfig(libpipewire-0.3)
BuildRequires: pkgconfig(libsystemd)

%description
Plasma Camera with screen-relative orientation, front camera framing modes,
exposure presets, manual controls, JPEG quality, and tap-to-focus.

%prep
printf '%%s  %%s\n' '%{upstream_sha512}' '%{SOURCE0}' | sha512sum --check --strict
%autosetup -p1 -n %{upstream_name}-%{upstream_version}

%build
%cmake_kf6 -DBUILD_TESTING=ON -DCMAKE_REQUIRE_FIND_PACKAGE_Wayland=ON -DUKE_PLASMA_CAMERA_VERSION=%{version}
%cmake_build

%install
%cmake_install
%find_lang %{upstream_name} --with-man --with-qt --all-name

%check
%ctest
bash tests/meeting-eis-profile.sh %{buildroot}%{_libexecdir}/uke-meeting-camera
desktop-file-validate %{buildroot}%{_kf6_datadir}/applications/org.kde.plasma.camera.desktop
grep -Fx 'Icon=org.kde.plasma.camera' %{buildroot}%{_kf6_datadir}/applications/org.kde.plasma.camera.desktop
cmp logo.png %{buildroot}%{_datadir}/icons/hicolor/128x128/apps/org.kde.plasma.camera.png
appstream-util validate-relax --nonet %{buildroot}%{_metainfodir}/org.kde.plasma.camera.appdata.xml
QT_QPA_PLATFORM=offscreen %{buildroot}%{_bindir}/plasma-camera --version | grep -Fx 'plasma-camera %{version}'
%{buildroot}%{_libexecdir}/uke-meeting-camera --version | grep -Fx 'uke-meeting-camera %{version}'
%{buildroot}%{_libexecdir}/uke-camera-gyro --version | grep -Fx 'uke-camera-gyro %{version}'

%files -f %{upstream_name}.lang
%license LICENSES/* logo.png.license
%{_bindir}/plasma-camera
%{_libexecdir}/uke-meeting-camera
%{_libexecdir}/uke-camera-gyro
%{_unitdir}/uke-camera-gyro.service
%{_userunitdir}/uke-meeting-camera.service
%{_datadir}/dbus-1/system-services/org.senemos.Uke.CameraGyro1.service
%{_datadir}/dbus-1/system.d/org.senemos.Uke.CameraGyro1.conf
%{_datadir}/polkit-1/actions/org.senemos.uke.camera-gyro.policy
%{_kf6_datadir}/applications/org.kde.plasma.camera.desktop
%{_datadir}/icons/hicolor/128x128/apps/org.kde.plasma.camera.png
%{_metainfodir}/org.kde.plasma.camera.appdata.xml
%{_kf6_datadir}/config.kcfg/plasma-camera.kcfg

%changelog
* Mon Dec 28 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.41.4-1
- Wait for a matching camera frame and keep the selfie orientation chosen at capture.
- Ignore stale anti-flicker measurements after switching cameras or changing settings.
- Resume silent recordings and finish video output before closing the window.
- Report incomplete MP4 output and preserve the last successful capture.

* Mon Dec 28 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.41.3-1
- Skip hidden preview work and pace camera requests on completion.
- Validate frame data, avoid redundant copies and reuse chroma calculations.
- Save photo metadata in one pass and keep simultaneous shots separate.

* Sun Dec 27 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.41.2-1
- Use the Camera logo in the launcher and window, including the embedded fallback.

* Sun Dec 27 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.41.1-1
- Retry missing focus samples and accept late delivery within the original illumination window.

* Sun Dec 27 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.41.0-1
- Pause hidden or locked previews and resume with the selected lens.
- Keep active captures running and clear old frames on camera release.
- Include binned preview, shading, shutter sound and flash controls together.

* Sun Dec 27 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.40.0-1
- Offer flash intensity and continuous light levels and start assistance during focus search.

* Sun Dec 27 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.39.0-1
- Synchronize capture readiness when attaching the camera.
- Play the system shutter sound after saving photos, with a switch in Settings.

* Sat Dec 26 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.38.0-1
- Request a binned rear preview and restore the full stream for stills.
- Align factory shading with the processed crop on both cameras.

* Sat Dec 26 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.37.0-1
- Combine mode-specific capture tools in one panel and animate a linear zoom scale.
- Support front mirroring, panorama guidance and one-shot document detection.

* Sat Dec 26 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.36.0-1
- Separate large viewfinder frames from capture and preserve camera buffer lifetimes.

* Sat Dec 26 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.35.0-1
- Toggle full screen, support KWin actions and respect rounded corners.
- Use an expanding frosted zoom scale with continuous drag input.

* Sat Dec 26 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.34.0-1
- Use Kirigami tabs for zoom and framing and follow the KWin button layout.
- Slide menus down from the toolbar and reduce blur texture sizes.

* Sat Dec 26 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.33.1-1
- Handle short swipes and repeated taps without waiting for the previous scroll.
- Restore accessible actions in camera settings.

* Sat Dec 26 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.33.0-1
- Center capture modes after dragging and add elastic end stops.
- Use Kirigami colors and controls with an optional frosted preview.

* Sat Dec 26 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.32.1-1
- Fit automatic video to the camera and encoder and clean up empty attempts.

* Wed Dec 23 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.32.0-1
- Add factory shading, D50 white balance, motion-assisted video and in-app window controls.
- Animate selfie framing and photo review with pull-down dismissal.

* Wed Dec 23 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.31.0-1
- Extend preview blur across both edges and integrate the camera menus and settings panel.

* Wed Dec 23 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.30.0-1
- Add optional live blur, use front and rear metering and refine stabilization, burst rejection and phase sampling.

* Wed Dec 23 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.29.1-1
- Bound preview backlog, save JPEGs off the UI thread and shorten touch feedback.

* Wed Dec 23 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.29.0-1
- Add an embedded gallery, adjustable viewfinder fit and camera-specific framing controls.

* Wed Dec 23 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.28.0-1
- Adapt the shutter to screen orientation and add a swipeable mode strip and zoom presets.

* Tue Dec 22 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.27.0-1
- Match rear exposure periods to confirmed SIP1328 lighting measurements.

* Tue Dec 22 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.26.0-1
- Remember sensor anti-flicker settings and default to 50 Hz in the Istanbul time zone.

* Tue Dec 22 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.25.2-1
- Account for shutter headroom after transient rear gain metadata clears.

* Tue Dec 22 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.25.1-1
- Guard rear metering against stale gain reports on reopen.

* Tue Dec 22 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.25.0-1
- Follow the primary camera when a matching internal video microphone is available.

* Tue Dec 22 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.24.1-1
- Limit startup corrections across delayed preview frames.

* Tue Dec 22 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.24.0-1
- Meter dim rear previews at startup and add a numeric exposure check.

* Tue Dec 22 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.23.1-1
- Check same-colour vertical controls near strong edges and bound focus interpolation error.

* Tue Dec 22 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.23.0-1
- Pair the rear preview with RAW10 for phase-guided touch focus and contrast verification.

* Tue Dec 22 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.22.1-1
- Correct focus light timing on delayed previews and report RAW sample coverage.

* Tue Dec 22 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.22.0-1
- Add optional rear photo band reduction, flash-on focus assistance and RAW pattern checks.

* Tue Dec 22 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.21.0-1
- Meter a neutral gray card with rear light and optional front color stability checks.
- Invalidate stale focus and exposure decisions on changes in ambient light.

* Sun Dec 13 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.20.0-1
- Allow automatic exposure and colour to settle before a still capture.
- Limit noise and edge corrections to automatic stills on the two Uke sensors.
- Reject colour motion in HDR and scene changes during night stacking.

* Sun Dec 13 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.19.0-1
- Validate meeting profiles offline and support the calibrated front 416 Hz gyro request.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.18.0-1
- Add Breeze icons to camera modes, framing, QR and recording actions.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.17.0-1
- Add dual-camera picture-in-picture, half-speed video and panorama capture.
- Add ISO-equivalent presets and reserve time for the final touch-focus check.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.16.0-1
- Recover difficult touch focus targets and add capture ratios and a persistent self-timer.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.15.1-1
- Keep mirrored front camera frames upright in both portrait orientations.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.15.0-1
- Add actionable QR scans from the camera and image files, including Wi-Fi joining.
- Verify exposure brackets and align frames for HDR and Night photos.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.14.0-1
- Add an optional calibrated meeting camera and a shared EIS preference.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.13.0-1
- Show the anti-flicker modes reported by supported camera sensors and follow changes from other V4L2 clients.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.12.5-1
- Detect weaker document edges and distinguish the page from its backing surface.

* Fri Dec 11 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.12.4-1
- Initialize the video encoder before waiting for the audio clock.

* Thu Dec 10 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.12.3-1
- Keep recorded video frames on the submitted audio timeline through repeated pauses.

* Thu Dec 10 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.12.2-1
- Align video with captured audio when recording starts or resumes.

* Thu Dec 10 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.12.1-1
- Fill the active display when illuminating selfies.

* Thu Dec 10 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.12.0-1
- Add an optional screen fill light for front-camera still photos.

* Thu Dec 10 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.11.1-1
- Size selectable frame-rate rows before the list view attaches.

* Thu Dec 10 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.11.0-1
- Select resolution and frame rate as a pair and optionally show measured camera FPS.

* Thu Dec 10 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.10.1-1
- Set sharing dialog geometry on its enclosing item.

* Thu Dec 10 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.10.0-1
- Add quick review, sharing, and Trash actions for the most recent saved capture.

* Thu Dec 10 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.9.0-1
- Add on-demand QR and barcode scanning with result preview and actions.

* Thu Dec 10 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.8.2-1
- Stop viewfinder gestures from interrupting page corner dragging during review.

* Thu Dec 10 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.8.1-1
- Restore document preview sizing and corner dragging in the review dialog.
- Keep the V4L2 sensor mode list scrollable.

* Wed Dec 09 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.8.0-1
- Add page detection, manual corner correction and multi-page PDF export.
- Expose V4L2 sensor formats and frame timing in the app and JSON CLI.

* Wed Dec 09 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.7.0-1
- Sample a neutral white balance reference in the viewfinder.
- Use active recording time for video frame timestamps and reduce stabilization scaling work.

* Wed Dec 09 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.6.0-1
- Add viewfinder exposure controls, zoom presets and framing guides.
- Add Night and HDR photos, video pause, audio metering and optional stabilization.

* Wed Dec 09 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.5.1-1
- Clear continuous camera lighting when the launcher stops the application.

* Wed Dec 09 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.5.0-1
- Add automatic, off, photo flash and continuous light modes.
- Add pinch and slider zoom to the viewfinder and save the matching framing.

* Wed Dec 09 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.4.0-1
- Put individual Pro controls in the viewfinder toolbar.
- Recheck recent rear focus locks and use observed capture timing for lens settling.

* Wed Dec 09 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.3.0-1
- Add front Normal and Wide angle modes for preview, photos, and video.
- Add automatic and shutter-priority exposure presets to Pro mode.

* Wed Dec 09 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.2.3-1
- Replace the rear touch focus sweep with a short range search and fresh confirmation.

* Wed Dec 09 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.2.2-1
- Shorten rear tap-to-focus using frame exposure and fewer lens moves.

* Tue Dec 08 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.2.1-1
- Lock rear focus faster at the tapped point and accept a new target during focusing.

* Tue Dec 08 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.2.0-1
- Open Pro mode from the viewfinder and expose supported manual white balance, exposure compensation and lens position.
- Confirm touch autofocus after the final lens move.

* Mon Dec 07 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.1.1-1
- Keep both camera controls dialogs open independently of the menu.
- Allow the bounded rear focus scan to complete at lower preview frame rates.

* Mon Dec 07 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.1.0-1
- Add shutter, sensor gain, contrast, saturation and JPEG quality controls.
- Use the POCO Pad X1 rear lens for touch autofocus when the simple IPA lacks AF windows.
- Save a single valid full-size frame with JPEG quality 90 by default.

* Mon Dec 07 2026 Uke Linux <75160848+MCC45TR@users.noreply.github.com> - 1.0.0-1
- Package Plasma Camera with Uke viewfinder rotation, camera labels and tap-to-focus patches.
