%global debug_package %{nil}
URL: https://github.com/MCC45TR/uke-linux-hardware-support
Source0: uke-control-2.8.1.tar.xz
Source1: uke-control-frontend-contract.tar.xz
Source2: uke-control-published-spec.txt
Source3: input.json
Source4: copr-public-key.asc
Source6: uke-control-rollback.tar.xz
Source5: uke-control-package-update.tar.xz
Source7: uke-control-speech-overlay.tar.gz
Source8: uke-control-speech-parents.sha256
BuildRequires: pkgconfig(libspa-0.2) pipewire pipewire-libs pipewire-utils wireplumber dbus-daemon
ExclusiveArch: aarch64
SourceLicense: MIT AND Apache-2.0 AND GPL-3.0-or-later AND GPL-2.0-only AND (GPL-2.0-only WITH Linux-syscall-note) AND BSD-2-Clause AND BSD-3-Clause AND GPL-2.0-or-later
BuildRequires: dbus-daemon jq lua systemd-tools
BuildRequires: /usr/bin/busctl
BuildRequires: e2fsprogs dosfstools f2fs-tools
BuildRequires: gcc-c++ make pkgconfig(libdrm) pkgconfig(libsystemd) >= 257
BuildRequires: libdnf5-devel >= 5.4.6.0 pkgconfig(rpm)
BuildRequires: pkgconfig(jsoncpp) pkgconfig(blkid) pkgconfig(openssl)
BuildRequires: pkgconfig(libselinux) systemd-rpm-macros
BuildRequires: pkgconfig(ncursesw) ncurses-base
BuildRequires: pkgconfig(vterm)
BuildRequires: pkgconfig(wayland-client) wayland-devel wayland-protocols-devel
BuildRequires: selinux-policy-devel
BuildRequires: xfsprogs-devel
BuildRequires: findutils createrepo_c rpm-sign gnupg2 pkgconfig(fdisk)
%global uke_control_version 3.51.0
Name: uke-control
Version: %{uke_control_version}
Release: 1%{?dist}
License: MIT AND Apache-2.0 AND GPL-3.0-or-later AND GPL-2.0-only AND (GPL-2.0-only WITH Linux-syscall-note) AND BSD-2-Clause AND BSD-3-Clause AND GPL-2.0-or-later

Summary: Native Uke settings backend and command-line client
Provides: uke-control(frontend-v1) = 1
Provides: uke-control(sensor-selected-v1) = 1
Provides: uke-control(charge-threshold-pair-v1) = 1
Provides: uke-control(firmware-os4-cdsp-v1) = 1
Provides: uke-control(update-status-v1) = 1
Provides: uke-control(update-status-checkpoint-v2) = 1
Provides: uke-control(slot-selection-v1) = 1
Requires: uke-kernel-update(slot-selection-v1) >= 1
Provides: /usr/libexec/uke-control/frontend-request
Requires: util-linux-core util-linux systemd procps-ng
Requires: coreutils findutils rpm psmisc
Requires: /usr/bin/tar
Provides: uke-control(io-budget-archive-v1) = 1
Requires: ethtool >= 7.1
Requires: systemd-udev
Requires: dracut >= 111
Requires: f2fs-tools >= 1.16.0
Requires: policycoreutils
Requires: polkit selinux-policy-targeted
Requires: kmod
Requires: dialog e2fsprogs device-mapper dosfstools
Requires: libdnf5 >= 5.4.6.0
Requires: /usr/bin/dnf5 /usr/bin/curl /usr/bin/gpg /usr/bin/rpmkeys
Requires: uke-kernel-update >= 1.8.7
Requires: uke-kernel-update(rollback-policy-v1) >= 1
Requires: uke-kernel-update(transaction-v1) >= 1
Requires: (wireplumber >= 0.5.16 if wireplumber)
Recommends: /usr/lib64/spa-0.2/aec/libspa-aec-webrtc.so
Provides: ukectl = %{version}-%{release}
Provides: ukectl%{?_isa} = %{version}-%{release}
Provides: uke-control-tui = %{version}-%{release}
Provides: uke-control-tui%{?_isa} = %{version}-%{release}
Obsoletes: uke-control-tui < %{version}-%{release}
Provides: uke-control(channel-api) = 1
Provides: uke-control(fedora-returns-v1) = 1
Conflicts: uke-plasma-controls < 1.0.0-23

Requires(post): systemd
Requires(preun): systemd
Requires(postun): systemd




Requires: uke-control(aarch-64) = %{version}-%{release}
Requires: sysstat drm-utils
BuildRequires: clang compiler-rt libasan libubsan
BuildRequires: libasan libubsan
BuildRequires: bluez-libs-devel
BuildRequires: dbus-daemon systemd-udev pkgconfig(umockdev-1.0)
BuildRequires: gcc-c++ make systemd-rpm-macros
BuildRequires: jq
BuildRequires: rpm-build
BuildRequires: e2fsprogs
BuildRequires: openssl-devel
BuildRequires: pkgconfig(fdisk) pkgconfig(zlib) util-linux
BuildRequires: pkgconfig(libdrm)
BuildRequires: glib2 strace systemd
BuildRequires: pkgconfig(libsystemd) pkgconfig(wayland-client) pkgconfig(wayland-server)
Requires: (libstdc++%{?_isa} >= 16.2.1 or uke-libstdcxx%{?_isa} >= 16.2.1)
Requires: kmod bash systemd NetworkManager openssh-server chrony
Requires: util-linux-core coreutils grep
Requires: bluez
Requires: linux-firmware
Requires: (libcamera-ipa if wireplumber)
Requires: (pipewire-plugin-libcamera if wireplumber)
Requires: uke-firmware >= 3.0.304.0-21
Requires(pre): uke-firmware >= 3.0.304.0-21
Requires: (senemos-uke-linux-kernel-mainline-modules >= 7.2.9-1.53.native53 or senemos-uke-linux-kernel-mainline-unstable-modules >= 7.3.6-35)
Requires(pre): rpm systemd coreutils sed
Requires(posttrans): systemd coreutils sed
Provides: uke-usb-gadget-ownership-api = 2
Provides: uke-usb-manual-cdc-api = 2
Provides: uke-boot-integration(native-platform-profile-ready-v1) = 1
Provides: uke-boot-integration(factory-wlan-v1) = 1
Provides: uke-wifi-factory = 1.8.102-1.fc46
Obsoletes: uke-wifi-factory < 1.8.102-1.fc46
Provides: uke-boot-integration(factory-bluetooth-v1) = 1
Provides: uke-bluetooth = 1.8.102-1.fc46
Obsoletes: uke-bluetooth < 1.8.102-1.fc46
Provides: uke-boot-integration(touch-runtime-v1) = 1
Provides: uke-boot-integration(kernel-touch-dispatch-v1) = 1
Provides: uke-boot-integration(kernel-touch-input-v1) = 1
Provides: uke-boot-integration(kernel-touch-input-v2) = 1
Provides: uke-touchscreen = 1.8.102-1.fc46
Obsoletes: uke-touchscreen < 1.8.102-1.fc46
Provides: uke-kernel-update(alternating-checkpoint-v2) = 1
Conflicts: uke-control < 2.8.1-26
Requires: uke-cdsp-pogo-firmware >= 0.2-8
Provides: uke-kernel-update(cdsp-pogo-firmware-v1) = 1
Requires: uke-o82-color-profile >= 0.7.0-1
Provides: uke-kernel-update(o82-private-color-v5) = 1
Provides: uke-kernel-update(seamless-policy-v2) = 1
Provides: uke-kernel-update(current-trial-replacement-v1) = 1
Provides: uke-kernel-update(rollback-policy-v1) = 1
Provides: uke-kernel-update(slot-selection-v1) = 1
Requires: (libstdc++%{?_isa} >= 16.2.1 or uke-libstdcxx%{?_isa} >= 16.2.1) openssl-libs rpm
Requires: systemd >= 254
Requires: e2fsprogs
Requires: uke-installation-profile = 1.8.102-1.fc46
Provides: uke-kernel-update(userdata-ab) = 1
Provides: uke-kernel-update(guarded-automatic) = 1
Provides: uke-kernel-update(transaction-v1) = 1
Provides: uke-kernel-update(final-transaction-v2) = 1
Provides: uke-kernel-update(automatic-policy-migration-v1) = 1
Provides: uke-kernel-update(root-filesystem-v2) = 1
Provides: uke-kernel-update(current-slot-restore) = 1
Provides: uke-kernel-update(kernel-touch-client-v1) = 1
Provides: uke-kernel-update(userdata-fallback-v1) = 1
Provides: uke-kernel-update(trial-health-v2) = 1
Provides: uke-kernel-update(touch-status-v2) = 1
Provides: uke-kernel-update(qualified-firmware-cohort-v1) = 1
Provides: uke-kernel-update(inactive-slot-no-image-backup-v1) = 1
Provides: uke-kernel-update(device-local-video-import-v1) = 1
Provides: uke-installation-profile(rtc-counter-offset-v1) = 1
Provides: uke-installation-profile(rtc-secure-offset-v1) = 1
Requires: (libstdc++%{?_isa} >= 16.2.1 or uke-libstdcxx%{?_isa} >= 16.2.1) systemd
Requires: uke-boot-integration = 1.8.102-1.fc46
BuildRequires: clang gcc-c++ compiler-rt pkgconf-pkg-config
BuildRequires: pkgconfig(json-c) pkgconfig(lcms2) pkgconfig(openssl)
BuildRequires: pkgconfig(libdisplay-info)
Requires: e2fsprogs kmod
Source9: uke-boot-integration-1.8.102.tar.xz
Source10: 60-uke-filelists.conf
Source11: control-version.hpp
Source12: merge-kernel-spec.cpp
Source13: copr-control-kernel.sh
Source14: KERNEL-CONSOLIDATION.md
Source15: kernel-consolidation.sh
Source16: control-consolidated-spec.txt
Source17: unstable-release.hpp
Source18: runtime733-version.patch
Source19: retained-o82-color-0.7.0.tar.xz
Source20: unstable-release.cpp
BuildRequires: patch
Provides: uke-o82-color-profile = 0.8.1-1%{?dist}
Provides: uke-o82-color-profile%{?_isa} = 0.8.1-1%{?dist}
Obsoletes: uke-o82-color-profile <= 0.8.1-1%{?dist}
Provides: uke-boot-integration = 1.8.102-1%{?dist}
Provides: uke-boot-integration%{?_isa} = 1.8.102-1%{?dist}
Obsoletes: uke-boot-integration <= 1.8.102-1%{?dist}
Provides: uke-installation-profile = 1.8.102-1%{?dist}
Provides: uke-installation-profile%{?_isa} = 1.8.102-1%{?dist}
Obsoletes: uke-installation-profile <= 1.8.102-1%{?dist}
Provides: uke-kernel-update = 1.8.102-1%{?dist}
Provides: uke-kernel-update%{?_isa} = 1.8.102-1%{?dist}
Obsoletes: uke-kernel-update <= 1.8.102-1%{?dist}
Obsoletes: uke-control-client < %{version}-%{release}
Obsoletes: uke-control-client-devel < %{version}-%{release}
Provides: uke-control-tests = %{version}-%{release}
Provides: uke-control-tests%{?_isa} = %{version}-%{release}
Obsoletes: uke-control-tests < %{version}-%{release}

# UKE_CONTROL_SESSION_BRIDGE
Source21: uke-control-session-bridge.tar.xz
Source22: copr-control-session.sh
Source23: fold-session-spec.sh
BuildRequires: pkgconfig(alsa)
Provides: uke-speaker-orientation = 0.2.0-3%{?dist}
Provides: uke-speaker-orientation%{?_isa} = 0.2.0-3%{?dist}
Provides: uke-control(session-bridge-v1) = 1
Obsoletes: uke-speaker-orientation <= 0.2.0-2%{?dist}
# UKE_CONTROL_BOOT_HEALTH_REPORT
Source24: uke-control-boot-health.tar.xz
Source25: fold-health-spec.sh
Source26: copr-control-health.sh
BuildRequires: git-core
Provides: uke-control(kernel-health-report-v1) = 1
# UKE_CONTROL_CRITICAL_ROLLBACK
Source27: uke-control-critical-rollback.tar.xz
Source28: fold-critical-spec.sh
Source29: copr-control-critical.sh
Provides: uke-control(critical-rollback-v1) = 1
Provides: uke-control(critical-crash-count-v1) = 1
# UKE_CONTROL_BRIGHTNESS_CURVE
Source30: uke-control-brightness-curve.tar.xz
Source31: fold-brightness-spec.sh
Source32: copr-control-brightness.sh
Provides: uke-control(brightness-curve-v1) = 1
# UKE_CONTROL_SPEAKER_RUNTIME
Source33: uke-control-speaker-runtime.tar.xz
Source34: retained-speaker-runtime-0.4-3.tar.gz
Source35: fold-speaker-spec.sh
Source36: copr-control-speaker.sh
Source37: uke-control-session-fixes.tar.xz
Source38: copr-control-session-fixes.sh
Requires: bash curl jq alsa-utils
Provides: uke-speaker-runtime = 0.4-4%{?dist}
Provides: uke-speaker-runtime%{?_isa} = 0.4-4%{?dist}
Provides: uke-speaker-runtime(gain-readiness-v1) = 1
Provides: uke-control(speaker-runtime-v1) = 1
Obsoletes: uke-speaker-runtime <= 0.4-3%{?dist}
# UKE_CONTROL_NFC_CONSOLIDATION
Source39: uke-control-nfc.tar.xz
Source40: fold-nfc-spec.sh
Source41: copr-control-nfc.sh
BuildRequires: acl kernel-headers
Requires: /usr/bin/ir-ctl
%ifarch aarch64
Requires: uke-kernel(nfc-ir-v2) >= 1
%endif
Provides: uke-nfc-ir = 1.1.0-3%{?dist}
Provides: uke-nfc-ir%{?_isa} = 1.1.0-3%{?dist}
Provides: uke-device-access(nfc-ir-v1) = 1
Provides: uke-nfc-tag-client(abi1) = 1
Provides: uke-control(nfc-ir-integration-v1) = 1
Obsoletes: uke-nfc-ir <= 1.1.0-2%{?dist}
# UKE_CONTROL_NATIVE_PROXIMITY_SELECTION
Source42: 89-uke-native-proximity.rules
Source43: NATIVE-PROXIMITY-SELECTION.md
Source44: fold-native-proximity-spec.sh
Source45: copr-control-native-proximity.sh
Source46: native-proximity-source.json
Provides: uke-control(native-proximity-selection-v1) = 1
# UKE_CONTROL_CHARGE_OWNERSHIP
Source47: uke-control-charge.tar.xz
Source48: fold-charge-spec.sh
Source49: copr-control-charge-fold.sh
Source50: charge-fold-source.json
Requires: upower >= 1.91.5
Provides: uke-charge-control = 1.4.1-8%{?dist}
Provides: uke-charge-control%{?_isa} = 1.4.1-8%{?dist}
Obsoletes: uke-charge-control < 1.4.1-8%{?dist}
Provides: uke-control(charge-bridge-v1) = 1
# UKE_CONTROL_CHARGE_WAIT
Source51: uke-control-charge-wait.tar.xz
BuildRequires: gcc-c++ clang llvm make compiler-rt libasan libubsan nodejs
BuildRequires: pkgconfig(libsystemd) >= 257
BuildRequires: pkgconfig(libcrypto) jq
# UKE_CONTROL_BATTERY_OWNERSHIP
Source52: retained-battery-services-1.4.1-7.tar.xz
Source53: uke-control-battery-services.tar.xz
Source54: uke-battery.conf
Provides: uke-battery-observer = 1.4.1-8%{?dist}
Provides: uke-battery-observer%{?_isa} = 1.4.1-8%{?dist}
Obsoletes: uke-battery-observer < 1.4.1-8%{?dist}
Provides: uke-offline-charge = 1.4.1-8%{?dist}
Provides: uke-offline-charge%{?_isa} = 1.4.1-8%{?dist}
Obsoletes: uke-offline-charge < 1.4.1-8%{?dist}
Provides: uke-control(battery-services-v1) = 1
# UKE_CONTROL_ADAPTIVE_OWNERSHIP
Source55: uke-control-adaptive-services.tar.xz
BuildRequires: cmake ninja-build extra-cmake-modules
BuildRequires: qt6-qtbase-devel kf6-kcoreaddons-devel libksysguard-devel lm_sensors-devel
Provides: uke-adaptive-display = 1.0.16-18%{?dist}
Provides: uke-adaptive-display%{?_isa} = 1.0.16-18%{?dist}
Provides: config(uke-adaptive-display) = 1.0.16-18%{?dist}
Obsoletes: uke-adaptive-display < 1.0.16-18%{?dist}
Provides: uke-control(adaptive-integration-v1) = 1
Requires: iio-sensor-proxy(ssc) >= 1
Requires: uke-ssc-fileservice >= 2026.09.21-8
Requires: coreutils grep sed systemd-udev
Requires: ddcutil >= 3.0.2
Requires: libddcutil >= 3.0.2
Requires: systemd >= 256
Requires: (powerdevil >= 6.8.0 if plasma-workspace)
Requires: (kscreen >= 6.8.0 if plasma-workspace)
Requires: (ksystemstats >= 6.8.0 if plasma-workspace)
Requires: (libksysguard >= 6.8.0 if ksystemstats)
# Generate optional dependencies from the final Qt plugin with the build chroot RPM tools.
BuildRequires: rpm-build
%global _local_file_attrs %{?_local_file_attrs}%{?_local_file_attrs::}uke_adreno
%global __uke_adreno_path ^%{_libdir}/qt6/plugins/ksystemstats/libuke_adreno[.]so$
%define __uke_adreno_requires /usr/bin/bash %{SOURCE152}
%global __uke_adreno_provides %{_rpmconfigdir}/elfdeps --provides
%global __elf_exclude_path ^(/lib/modules/.*[.]ko?([.][[:alnum:]]*)?|%{_libdir}/qt6/plugins/ksystemstats/libuke_adreno[.]so)$
%global __glibc_exclude_path %{__uke_adreno_path}
Source56: uke-control-ssc-services.tar.xz
Source57: uke-fastrpc-notify-check-1.tar.xz
Source58: uke-fastrpc-files-1.tar.xz
Source59: uke-fastrpc-session-1.tar.xz
Source60: uke-control-fastrpc-provider.tar.xz
Source61: uke-control-pogo-integration.tar.xz
Source62: uke-control-selinux-integration.tar.xz
Source63: uke-control-closed-cover-health.tar.xz
Source64: uke-control-motion.tar.xz
Source65: original-fedora-motion-policy.rpm
BuildRequires: checkpolicy policycoreutils cpio bzip2
Provides: uke-control(motion1-v1) = 1
Requires(post): /usr/bin/restorecon
Provides: uke-control(closed-cover-health-v1) = 1
Provides: uke-control(selinux-kernel-abi-v1) = 1
Requires: /usr/bin/checkpolicy /usr/bin/gawk /usr/bin/bzip2
Requires: /usr/bin/semodule /usr/bin/selinuxenabled /usr/bin/getenforce /usr/bin/load_policy
BuildRequires: pkgconfig(Qt6Core) pkgconfig(Qt6DBus) openssl-devel patch pkgconfig(libcbor)
Requires(pre): systemd coreutils rpm
Requires(posttrans): systemd coreutils
Requires: uke-cdsp-pogo-firmware >= 0.2-9
Provides: uke-pogo-auth = 0.1-5%{?dist}
Provides: uke-pogo-auth%{?_isa} = 0.1-5%{?dist}
Provides: uke-pogo-desktop = 0.1-6%{?dist}
Provides: uke-pogo-desktop%{?_isa} = 0.1-6%{?dist}
Provides: uke-control(pogo-integration-v1) = 1
Provides: bundled(minkipc) = 1.0.0
Obsoletes: uke-pogo-auth < 0.1-5%{?dist}
Obsoletes: uke-pogo-desktop < 0.1-6%{?dist}
BuildRequires: fedora-gpg-keys libbsd libyaml
Provides: uke-ssc-fileservice = 2026.09.21-33%{?dist}
Provides: uke-ssc-fileservice%{?_isa} = 2026.09.21-33%{?dist}
Provides: uke-ssc-fileservice(oem-defaults-v1) = 1
Provides: uke-control(ssc-integration-v1) = 1
Obsoletes: uke-ssc-fileservice < 2026.09.21-33%{?dist}
Requires: /usr/share/uke-sensors/odm/json.lst
Requires: /usr/share/uke-sensors/sns_reg.conf
Requires: /usr/lib/firmware/qcom/uke/sensors/sns_tppe.so
Requires: /usr/bin/findmnt /usr/bin/grep /usr/bin/flock
Requires: fastrpc >= 1.0.8-1

# UKE_RGB_CHARGE_SOURCE_BEGIN
Source66: rgb-charge-status.patch
Source67: rgb-charge-source.json
Provides: uke-control(rgb-charge-status-v1) = 1
# UKE_RGB_CHARGE_SOURCE_END
# UKE_USB_API_OUTPUT_SOURCE_BEGIN
Source68: usb-api-output.patch
Source69: usb-api-output-source.json
Source70: rpm-api-output.sh
Source71: control20-parent-runtime.rpm
# UKE_USB_API_OUTPUT_SOURCE_END
# UKE_BOOT_IDENTITY22_HEADER_BEGIN
Source72: boot-status-unstable.patch
Source73: boot-status-unstable.sh
# UKE_BOOT_IDENTITY22_HEADER_END
# UKE_SETUP_CDC23_HEADER_BEGIN
Source74: setup-cdc-overlay.tar.xz
Source75: setup-cdc-native-proof.rpm
Source76: setup-cdc-source.json
Provides: uke-control(setup-cdc-v1) = 1
# UKE_SETUP_CDC23_HEADER_END
# UKE_SUPER_BOOT24_HEADER_BEGIN
Source77: super-boot-overlay.tar.xz
Source78: super-boot-source.json
Provides: uke-control(super-root-boot-v1) = 1
# UKE_SUPER_BOOT24_HEADER_END
# UKE_SUPER_SWAP25_HEADER_BEGIN
Source79: super-swap-overlay.tar.xz
Source80: super-swap-source.json
Provides: uke-control(logical-swap-v1) = 1
Provides: uke-control(setup-cdc-reboot-v1) = 1
Requires: android-tools device-mapper
# UKE_SUPER_SWAP25_HEADER_END
# UKE_BOOT_STARTUP26_HEADER_BEGIN
Source81: boot-startup-overlay.tar.xz
Source82: boot-startup-source.json
Provides: uke-control(boot-serialization-v1) = 1
# UKE_BOOT_STARTUP26_HEADER_END
# UKE_FACTORY_INPUTS27_HEADER_BEGIN
Source83: factory-inputs-overlay.tar.xz
Source84: factory-inputs-source.json
BuildRequires: uke-firmware(oem-display-inputs-v1) = 1
Requires: uke-firmware(oem-display-inputs-v1) = 1
Provides: uke-control(factory-update-inputs-v1) = 1
# UKE_FACTORY_INPUTS27_HEADER_END
# UKE_SWAP_READY28_HEADER_BEGIN
Source85: swap-ready-overlay.tar.xz
Source86: swap-ready-source.json
Provides: uke-control(swap-ready-v1) = 1
# UKE_SWAP_READY28_HEADER_END
# UKE_UKECTL29_HEADER_BEGIN
Source87: ukectl29-overlay.tar.xz
# UKE_UKECTL29_HEADER_END
# UKE_PIDFD30_HEADER_BEGIN
Source88: control-pidfd-wait-overlay.tar.xz
# UKE_PIDFD30_HEADER_END
# UKE_USB_RECOVERY31_HEADER_BEGIN
Source89: control-usb-recovery-overlay.tar.xz
Source90: control-charge-bands.patch
Source91: control-charge-bands-pre.sha256
Source92: control-charge-bands-post.sha256
Source93: battery-reported-capacity.patch
Source94: battery-reported-capacity.sha256
Source95: swap-admission-once.patch
Source96: swap-admission-once-pre.sha256
Source97: swap-admission-once-post.sha256
Source98: motion-tui-integration.patch
Source99: boot-image-view.patch
Source100: boot-image-view-before.sha256
Source101: boot-image-view-after.sha256
Source102: uke-managed-firmware-normal735-runtime.tar.xz
BuildRequires: nlohmann-json-devel binutils
BuildRequires: uke-firmware(factory-pogo-mcu-v1) >= 1
Source103: 0001-uke-boot-admit-signed-merged-kernel-layout.patch
Source104: merged-layout-before.sha256
Source105: merged-layout-after.sha256
Source106: 80-uke-charge-protection.rules
Source107: uke-charge-protection.service
Source108: 0108-uke-scan-super-uevents-without-forks.patch
Source109: 0109-uke-query-cdsp-fastrpc-capabilities.patch
Source110: 0110-keep-failed-candidate-out-of-boot-retries.patch
Source111: 0111-select-merged-normal-kernel-cohort.patch
Source112: normal-abi.sh
Source113: 0113-consolidate-super-geometry-queries.patch
Source114: 0114-validate-stable-super-snapshot.patch
Source115: uke-control-root-capacity54.tar.xz
Source116: 0115-probe-swap-signature-once.patch
Source117: uke-kernel-migration-check-7.3.5-18.fc46.aarch64.rpm
Source118: uke-control-boot-charge58.tar.xz
Source119: 0119-avoid-identical-inventory-writes.patch
Source120: inventory-contract.cpp
Source121: verify-inventory-source.sh
Source122: 0122-hold-plymouth-until-native-plasma-scanout.patch
Source123: https://kojipkgs.fedoraproject.org/packages/fastrpc/1.0.8/1.fc46/data/signed/91211fce/aarch64/fastrpc-1.0.8-1.fc46.aarch64.rpm
Source124: https://kojipkgs.fedoraproject.org/packages/fastrpc/1.0.8/1.fc46/data/signed/91211fce/aarch64/fastrpc-devel-1.0.8-1.fc46.aarch64.rpm
Source125: 61-uke-display-ddc.rules
Source126: uke-control-display-cvt.tar.xz
Source127: keep-newer-automatic-kernel.patch
Source128: uke-control-iris-prepare.tar.xz
Source129: uke-control-boot-notify.tar.xz
Source130: uke-control-display-dock.tar.xz
Source131: https://kojipkgs.fedoraproject.org/packages/quic-teec/1.0.2/3.fc46/data/signed/91211fce/aarch64/quic-teec-1.0.2-3.fc46.aarch64.rpm
Source132: https://kojipkgs.fedoraproject.org/packages/quic-teec/1.0.2/3.fc46/data/signed/91211fce/aarch64/quic-teec-devel-1.0.2-3.fc46.aarch64.rpm
Source133: 0133-check-early-firmware-when-staging.patch
Source134: verify-firmware-stage-order.sh
Source135: uke-o82-resolution-continuity.json
Source136: uke-o82-resolution-continuity.js
Source137: 40-uke-serial-reset.conf
Source138: uke-control-suspend-dsc-policy.tar.xz
Source139: 0139-close-owned-acm-tty-before-configfs-teardown.patch
Source140: 0140-check-owned-acm-tty-teardown.sh
Source141: 0141-allow-only-silent-fuser-no-users.patch
Source142: uke-offline-target-v1.tar.xz
Source143: uke-control-startup-2.17.5.tar.xz
Source144: ukectl-rust-startup.tar.xz
Source400: uke-media-runtime-fold.tar.xz
Source230: uke-shader-cache-1.8.0.tar.gz
Source231: uke-io-path-budget.patch
Source232: uke-iris-hevc.patch
Source233: uke-iris-cyclic-refresh.patch
Source234: uke-io-budget-copy.patch
Source235: uke-hdr-iris-sdr.patch
Source236: uke-selected-sensor-observation.patch
Source237: uke-mi-fc2-runtime.tar.xz
Source238: uke-control-startup-clock-observation.patch
Source239: uke-io-budget-directory-archive.patch
Requires: /usr/bin/mkdir /usr/bin/cat /usr/bin/flock /usr/bin/ln /usr/bin/mktemp /usr/bin/rm /usr/bin/rpm /usr/bin/sha256sum /usr/bin/sort
Provides: uke-shader-cache = 1.8.0-1%{?dist}
Obsoletes: uke-shader-cache <= 1.6.0-1%{?dist}
%global __requires_exclude_from ^/var/lib/waydroid/overlay/system/bin/uke-vulkan-check$
%global __provides_exclude_from ^/var/lib/waydroid/overlay/system/bin/uke-vulkan-check$
Requires: (waydroid-selinux if waydroid)
Requires: (selinux-policy-targeted if waydroid)
Requires: (uke-kernel-default(waydroid-netd) >= 1 if (waydroid and senemos-uke-linux-kernel-mainline-unstable-singleboot))
Requires(posttrans): /usr/bin/rpm /usr/bin/systemd-tmpfiles
Provides: uke-waydroid-integration = 0.1.0-9%{?dist}
Provides: uke-waydroid-integration%{?_isa} = 0.1.0-9%{?dist}
Provides: uke-waydroid-diagnostics = 0.1.0-9%{?dist}
Obsoletes: uke-waydroid-integration <= 0.1.0-9%{?dist}
Obsoletes: uke-waydroid-diagnostics < 0.1.0-4
Source145: motion-rust-payload.patch
Source146: pogo-desktop-rust-payload.patch
Source147: uke-control-adreno-rust.tar.xz
Source148: uke-control-nt36532-rust.tar.xz
Source149: uke-control-os4-stock-firmware.patch
Source150: legacy-four-unit-migrations.fixture
Source151: legacy-speaker-motion-migrations.fixture
Source152: adreno-conditional-requires.sh
Source153: posix-spawn-compat.rs
Source154: posix-spawn-linker.sh
Source155: wireplumber-microphone.rs
Source156: uke-microphone.lua
Source157: 96-uke-microphone-policy.conf
Source158: wireplumber-microphone.sh
Source159: uke-userdata-stage.service
Source160: uke-kwin-fallback
Source161: kwin-fallback.sh
Source162: uke-fex-vulkan
Source163: fex-native-vulkan.json
Source164: fex-vulkan.md
Source165: uke-playback-fallback.lua
Source166: 97-uke-playback-fallback.conf
Source167: playback-fallback.sh
Source168: audio-fallback.md
Source175: uke-zram-recompress
Source176: zram-recompression.sh
Source177: zram-recompression.md
Source178: uke-damon-cold
Source179: damon-cold.sh
Source180: damon-cold.md
Source181: uke-psi-background.cpp
Source182: psi-background-test.cpp
Source183: psi-background.md
Source184: uke-local-ai
Source185: local-ai.md
Source186: ethernet-autosuspend.md
Source190: uke-userspace-rollback
Source191: userspace-rollback.md
Source192: uke-control-defer-stage-clock-source-only.patch
Source194: uke-krdp-share
Source195: krdp-share.md
Source196: uke-runtime-pm-transitions.patch
Source197: uke-cec-audio-status.patch
Source198: uke-report-collector-status.patch
Source199: uke-ufs-counter-sample.patch
Source200: uke-usb-webcam-management.patch
Source201: uke-control-stage-late-clock.patch
Source202: uke-control-stage-recheck-power.patch
Source203: uke-control-sensor-trim-owned.patch
Source204: uke-usb-maintenance-cli.patch
Source205: uke-content-input-grace.patch
Source206: uke-ufs-report.patch
Source207: uke-report-collection-diff.patch
Source208: uke-report-msm-kms.patch
Source209: uke-fallback-misc-selector.patch
Source210: uke-storage-variant.patch
Source211: uke-display-without.patch
Source212: uke-early-boot-health.patch
Source213: uke-wifi-hotspot-profile.patch
Source214: uke-cec-source-status.patch
Source215: uke-update-readonly-sandbox.patch
Source216: uke-usb-host-policy.patch
Source217: uke-iris-transport-stream.patch
Recommends: /usr/bin/iw /usr/bin/nmcli
Requires: /usr/bin/tar /usr/bin/awk
Recommends: ((pipewire-gstreamer and gstreamer1-plugins-base) if wireplumber)
Requires: /usr/bin/busctl /usr/bin/cmp
BuildRequires: pkgconfig(wireplumber-0.5) pkgconfig(gobject-2.0)
# The module is loaded by the optional original WirePlumber process.
%global __requires_exclude ^libwireplumber-0[.]5[.]so[.]0.*$
BuildRequires: cmake
BuildRequires: pkgconfig(gstreamer-1.0)
Recommends: (mpv if plasma-workspace)
Recommends: (pipewire-gstreamer if plasma-workspace)
BuildRequires: cargo-rpm-macros
BuildRequires: crate(libc/default)
BuildRequires: crate(serde/default) crate(serde_json/default) crate(serde_json/preserve_order)
BuildRequires: crate(serde_json/float_roundtrip)
BuildRequires: crate(wayland-client/default) crate(wayland-protocols/client) crate(wayland-protocols/staging)
BuildRequires: crate(ashpd/default) crate(ashpd/screencast) crate(gstreamer/default) crate(serde/derive)
BuildRequires: crate(tokio/macros) crate(tokio/net) crate(tokio/rt) crate(tokio/time)
Provides: uke-control(offline-target-generator-v1) = 1
BuildRequires: pkgconfig(ext2fs) pkgconfig(mount)
Provides: uke-control(root-capacity-guard-v1) = 1
BuildRequires: perl-interpreter
Provides: uke-control(normal-release-abi-v1) = 1
BuildRequires: systemd-udev
Requires: coreutils e2fsprogs grep /usr/bin/systemd-detect-virt
Requires: uke-firmware(factory-pogo-mcu-v1) >= 1
# UKE_USB_RECOVERY31_HEADER_END
# UKE_JOURNAL_BOOT_ORDER
Source9000: uke-control-journal-boot-order.tar.xz
# UKE_SPEAKER_DISCOVERY
Source9001: uke-control-speaker-discovery.tar.xz
BuildRequires: umockdev
Source9911: uke-control-face-unlock.tar.xz
BuildRequires: pkgconfig(gstreamer-app-1.0) pkgconfig(gstreamer-video-1.0)
BuildRequires: pkgconfig(opencv4) pkgconfig(pam)
Requires: libcamera-gstreamer
Provides: uke-control(face-unlock-v1) = 1

%description
Native Uke device control, terminal and client interfaces, with the retained
installation classifier and automatic alternating kernel delivery in one runtime
package. Original DNF triggers the existing admitted updater after transactions.
Persistent preferences, recovery gates and original desktop packages remain.

%prep
mkdir -p %{_builddir}/uke-face-unlock
printf '%%s  %%s\n' e60debe743d320998f8c12b71dc881a5fc9dbaf8e64f23e589182cac7b44304e '%{SOURCE9911}' | sha256sum -c --strict
tar -xJf '%{SOURCE9911}' -C %{_builddir}/uke-face-unlock
(cd %{_builddir}/uke-face-unlock && sha256sum -c --strict models/SHA256SUMS)
echo "7924110f0c1830740fc96fbdc4439cf454e9a5f0806282d0c418f17e88d85fda %{SOURCE237}" | sha256sum --check --strict
tar -xJf "%{SOURCE237}" -C %{_builddir}
(cd %{_builddir}/uke-mi-fc2 && sha256sum -c --strict --quiet SHA256SUMS)
printf '%%s  %%s\n' 419b00f08fd8fb4d354da2ceec0a7ac1e2f19da87b07583a670c0047acc1def3 %{SOURCE230} | sha256sum --check --strict
tar -xzf %{SOURCE230} -C %{_builddir}
printf '%%s  %%s\n' 128cd0f6d75f5f2e3ca473767e249f41da5aebd76369a550924c4cd190a08dc7 %{SOURCE400} | sha256sum -c --strict --quiet
tar -xJf %{SOURCE400} -C %{_builddir}
(
cd %{_builddir}
echo f39969f2ae502c81bac1dc0bbb39337797038c0e87e8f0a0306ca7b00b44dbe9 "%{SOURCE148}" | sha256sum -c --strict
tar -xJf "%{SOURCE148}"
cd uke-touch-thp
sha256sum --check --strict --quiet SHA256SUMS
%cargo_prep
)
(
cd %{_builddir}
echo b5ec9b7fe5ad1e833f758250a764cfff82993f5f673d99bddce3a342c11c4c21 "%{SOURCE144}" | sha256sum -c --strict
tar -xJf "%{SOURCE144}"
echo eda616c1f2235b221773c736f8118842e6bf93d70461dee32550c48b846bf165 "%{SOURCE192}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE192}
git apply --whitespace=error %{SOURCE192}
echo f187afc4fed425a119bc3d4dd822c2829a201157011bb709a7c3ceae14cebe13 "%{SOURCE196}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE196}
git apply --whitespace=error %{SOURCE196}
echo a68f9ea6c4198f5736ea81bd6de96b36fe492dcfa5db732eedf86e53841fd0a3 "%{SOURCE197}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE197}
git apply --whitespace=error %{SOURCE197}
echo 381f8f1dd8546cb773af96e6df0f78be17bbd5862088ae8b8b100efa2f1c6c90 "%{SOURCE198}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE198}
git apply --whitespace=error %{SOURCE198}
echo 400229d312c580252828cb224b78afc7ed8c0ad6b6cdaf2cf1479424177044ed "%{SOURCE199}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE199}
git apply --whitespace=error %{SOURCE199}
echo e24e37e561345f7e76284e4e94f13a1bd68d225dd4d31b78679c65f82b79efe6 "%{SOURCE200}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE200}
git apply --whitespace=error %{SOURCE200}
echo d27a054ff1a12ecae36e99fd09841040f78400c9604181af72dbd344ba250e79 "%{SOURCE201}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE201}
git apply --whitespace=error %{SOURCE201}
echo d6f79715f81a35f061320abdb6fde0a93b260caefcd916b8bbf628e0a9e6064c "%{SOURCE202}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE202}
git apply --whitespace=error %{SOURCE202}
echo c289744201e14d02da44f490bbf2b5ac97004f64f2b83fc564d10464de395eeb "%{SOURCE203}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE203}
git apply --whitespace=error %{SOURCE203}
echo 315424a68d4a7c8f498ad43136bfc613739a336cf749b4d66aa381e27155b917 "%{SOURCE204}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE204}
git apply --whitespace=error %{SOURCE204}
echo f430c79a11853c5150a7d6fc5576682da63eb66f120f3a6ce8401693fea101a9 "%{SOURCE205}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE205}
git apply --whitespace=error %{SOURCE205}
echo 6e679b68da843cf49fce2c54ec324e9530c7416b4933b0ba5dbd65e3ec63fd40 "%{SOURCE206}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE206}
git apply --whitespace=error %{SOURCE206}
echo 4c4b61ade235c2aaff8402c5098edef64298067dc0071e6da580dd171594808b "%{SOURCE207}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE207}
git apply --whitespace=error %{SOURCE207}
echo 081f371e6eee543be22bd214b1c4abfcbd1b9e28addb4bd29719d6c8ef380e64 "%{SOURCE208}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE208}
git apply --whitespace=error %{SOURCE208}
echo c9ddf4efeb1f9da213a9fe575f94abe5e670a69373397aec0a51999bb3ab28dd "%{SOURCE209}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE209}
git apply --whitespace=error %{SOURCE209}
echo caaf1cde5376e9a78115f678114d5620d21be7f1774396cf276417332e84667e "%{SOURCE210}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE210}
git apply --whitespace=error %{SOURCE210}
echo 1cf3fde82914596e803e6917eb92df56cbe19e27018475d255d8354d46a312d3 "%{SOURCE211}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE211}
git apply --whitespace=error %{SOURCE211}
echo 738f3864d988addcd054013344c41814b7ee97134f7daa2cf25c3157ba98a557 "%{SOURCE212}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE212}
git apply --whitespace=error %{SOURCE212}
echo 1c60ba9726c604508d8480765df1752d32a5da91b4a92f6863f0c188016f6f35 "%{SOURCE213}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE213}
git apply --whitespace=error %{SOURCE213}
echo e1dca052c95b4777979132e9dea2fafcfb1294b7e940bf3030c78a4a85405de4 "%{SOURCE214}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE214}
git apply --whitespace=error %{SOURCE214}
echo 0a49393d7f39a566492c702eaebe207f783b63473ae2cebb70b3747e4f762450 "%{SOURCE215}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE215}
git apply --whitespace=error %{SOURCE215}
echo 2da6176d4582a268b57f63f92ee8808ceb5324a8e3bd5bd8f1a2e9149f58e64c "%{SOURCE216}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE216}
git apply --whitespace=error %{SOURCE216}
echo 59827ddf02d6cbd3f3e6140dfdb79c8d8bba8391e33736bd9b73c2b354546109 "%{SOURCE217}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE217}
git apply --whitespace=error %{SOURCE217}
cd ukectl
printf '%%s  %%s\n' 607eb11506b4ec8a32d678232f87ad3306507b9246e9de30d5cbeafef9060cd7 %{SOURCE149} | sha256sum -c --strict --quiet -
git apply --check --whitespace=error %{SOURCE149}
git apply --whitespace=error %{SOURCE149}
for input in Cargo.toml tools/fastrpc-integration/Cargo.toml tools/speaker-runtime/Cargo.toml; do
    sed -i 's/^version = "3\.\(2\.2\|4\.0\|33\.0\)"$/version = "%{uke_control_version}"/' "$input"
    grep -Fx "version = \"%{uke_control_version}\"" "$input" >/dev/null
done
%cargo_prep
)
(
offline=%{_builddir}/uke-offline-target-v1
echo 731d4ba18ebf20f258da07b402a7ac6a33784ff646937615d1fc6df37373f813 "%{SOURCE142}" | sha256sum -c --strict
mkdir "$offline"
tar -xJf "%{SOURCE142}" -C "$offline"
(cd "$offline"; sha256sum --strict -c SHA256SUMS)
)
# Preserve the exact original Fedora FastRPC implementation used by the
# hardware-free fixtures when Rawhide has moved to a different release.
(
reference=%{_builddir}/uke-fastrpc-fedora-reference
qcomtee=%{_builddir}/uke-qcomtee-fedora-sdk
mkdir "$reference" "$reference/root" "$reference/trust" "$qcomtee" "$qcomtee/pkgconfig"
rpmkeys --dbpath "$reference/trust" --import /usr/share/pki/rpm-gpg/RPM-GPG-KEY-fedora-46-primary
sha256sum -c --strict <<'UKE_FASTRPC_RPMS'
099b47aa0601322a6d872fb908f553b220b5899713485e6f9084e8819b28d5bd  %{SOURCE123}
0178e291ddd6b15e9d1b071a61fecd594734fb3aadefd21e45aad1273e28fa4e  %{SOURCE124}
UKE_FASTRPC_RPMS
sha256sum -c --strict <<'UKE_QCOMTEE_RPMS'
5bced7aae02e6369cd8ca34de8f2c580ac92cd602df8d8c36f501745180711be  %{SOURCE131}
119297caaca64b7bf9965ae01878d9d09373b0f44c4fc77965f473b9f96dd40e  %{SOURCE132}
UKE_QCOMTEE_RPMS
for package in %{SOURCE123} %{SOURCE124} %{SOURCE131} %{SOURCE132}; do
    rpmkeys --dbpath "$reference/trust" --checksig -v "$package" > "$reference/verification"
    grep -Fq 'key fingerprint: d924b10d3e810dabdd8b56b596e7e91491211fce: OK' "$reference/verification"
    ! grep -Eq 'NOKEY|BAD|NOT OK' "$reference/verification"
    case "$package" in
        */quic-teec-*) destination=$qcomtee ;;
        *) destination=$reference/root ;;
    esac
    rpm2cpio "$package" | (cd "$destination" && cpio -idm --quiet --no-absolute-filenames)
done
sed -e "s|^libdir=\"%{_libdir}\"$|libdir=\"$qcomtee%{_libdir}\"|" \
    -e "s|^includedir=\"%{_includedir}\"$|includedir=\"$qcomtee%{_includedir}\"|" \
    "$qcomtee%{_libdir}/pkgconfig/qcomtee.pc" > "$qcomtee/pkgconfig/qcomtee.pc"
grep -Fxq "libdir=\"$qcomtee%{_libdir}\"" "$qcomtee/pkgconfig/qcomtee.pc"
grep -Fxq "includedir=\"$qcomtee%{_includedir}\"" "$qcomtee/pkgconfig/qcomtee.pc"
(
    cd "$reference/root" || exit
    find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum > "$reference/extracted.sha256"
)
)

# Admit the reviewed source for the existing device-local firmware helper.
cdsp=%{_builddir}/uke-cdsp-normal-firmware
mkdir -p "$cdsp/inputs"
printf '%s  %s\n' fb308f27fed4c52a47afddcd98b72e64dc4fcc938388fea5bbacdc1de3f25eb3 %{SOURCE102} | sha256sum -c --strict
tar -xJf %{SOURCE102} -C "$cdsp/inputs"
(cd "$cdsp/inputs"; sha256sum -c --strict --quiet SHA256SUMS)
motion_overlay=%{_builddir}/uke-control-motion
mkdir "$motion_overlay"
tar -xJf %{SOURCE64} -C "$motion_overlay"
(cd "$motion_overlay";sha256sum -c --strict --quiet SHA256SUMS;node uke-control/packaging/motion-assets.mjs --check)
(
cd "$motion_overlay/uke-control"
printf '%%s  %%s\n' f35623affeefe33823fe1c8903155fb6aeed68f92558ce244a437bfd2679356b packaging/check-motion-integration.sh | sha256sum -c --strict --quiet -
git apply --check --whitespace=error %{SOURCE98}
git apply --whitespace=error %{SOURCE98}
printf '%%s  %%s\n' c1ba07bf2b3064bf8c2a866197a9aee4cc3dbd08421dc4ada0a15a329806daa5 packaging/check-motion-integration.sh | sha256sum -c --strict --quiet -
printf '%%s  %%s\n' 6f80136a113877bc4b8b9042208a822f0b67d0fe5fb41288ac994f44f4064b5c %{SOURCE145} | sha256sum -c --strict --quiet -
git apply --check --whitespace=error %{SOURCE145}
git apply --whitespace=error %{SOURCE145}
printf '%%s  %%s\n' 5da35822dd85bb2bf427ff8c419fb5a369f892b1bc8bc2835c6a2a537a52018d packaging/check-motion-integration.sh | sha256sum -c --strict --quiet -
)
selinux_overlay=%{_builddir}/uke-control-selinux-integration
mkdir "$selinux_overlay"
tar -xJf %{SOURCE62} -C "$selinux_overlay"
(cd "$selinux_overlay";sha256sum -c --strict --quiet SHA256SUMS)
pogo_overlay=%{_builddir}/uke-control-pogo-integration
mkdir "$pogo_overlay"
tar -xJf %{SOURCE61} -C "$pogo_overlay"
(cd "$pogo_overlay";sha256sum -c --strict --quiet SHA256SUMS)
(
cd "$pogo_overlay"
printf '%%s  %%s\n' de0ced7e3768a980949ea85b31a9ba6b67b2f37616af0b5876aa73e92e37a8a5 packaging/check-pogo-integration.sh | sha256sum -c --strict --quiet -
printf '%%s  %%s\n' 3303f8f9e5b5220b9ef86eb038528e80978d21466f043b36a834073f1982057e %{SOURCE146} | sha256sum -c --strict --quiet -
git apply --check --whitespace=error %{SOURCE146}
git apply --whitespace=error %{SOURCE146}
printf '%%s  %%s\n' c23fb4503398a6c9b1d08fea62c30e9bf6997e9779b741a1bd71005b8a390a8d packaging/check-pogo-integration.sh | sha256sum -c --strict --quiet -
)
mkdir -p "$pogo_overlay/auth/upstream/minkipc" "$pogo_overlay/auth/upstream/quic-teec" "$pogo_overlay/auth/upstream/qcbor"
for library in minkipc quic-teec qcbor;do
 tar -xzf "$pogo_overlay/upstreams/$library.tar.gz" --strip-components=1 -C "$pogo_overlay/auth/upstream/$library"
done
(cd "$pogo_overlay/auth";patch -p1 --fuzz=0 < uke-pogo-auth/patches/0001-qcomtee-refuse-credential-encoding-errors.patch)

fastrpc_overlay=%{_builddir}/uke-control-fastrpc-provider
mkdir "$fastrpc_overlay"
tar -xJf %{SOURCE60} -C "$fastrpc_overlay"
(cd "$fastrpc_overlay";sha256sum -c --strict --quiet SHA256SUMS)
%setup -q -n uke-control-2.8.1
(
mkdir -p "%{_builddir}/uke-control-2.8.1/work/uke-control"
cd '%{_builddir}/uke-control-2.8.1/work/uke-control'
rm -rf 'uke-control-2.8.1'
/usr/bin/rpmuncompress -x '%{_builddir}/uke-control-2.8.1/inputs/uke-control/uke-control-2.8.1.tar.xz'
STATUS=$?
if [ $STATUS -ne 0 ]; then
  exit $STATUS
fi
cd 'uke-control-2.8.1'
/usr/bin/chmod -Rf a+rX,u+w,g-w,o-w .

(
mkdir -p "%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control"
cd '%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control'
rm -rf 'uke-control-2.8.1'
/usr/bin/rpmuncompress -x '%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/inputs/uke-control/uke-control-2.8.1.tar.gz'
STATUS=$?
if [ $STATUS -ne 0 ]; then
  exit $STATUS
fi
cd 'uke-control-2.8.1'
/usr/bin/chmod -Rf a+rX,u+w,g-w,o-w .



)


)

mkdir -p %{_builddir}/uke-control-frontend-contract
tar -xJf %{SOURCE1} -C %{_builddir}/uke-control-frontend-contract
mapfile -t package_sources < <(find %{_builddir}/uke-control-2.8.1/work -type f -path '*/src/packages.cpp')
test ${#package_sources[@]} = 1
package_root=${package_sources[0]%/src/packages.cpp}
tar -xJf %{SOURCE5} -C "$package_root"
printf '%s\n' 'include tests/package-policy.mk' >> "$package_root/Makefile"
printf '%s\n' 'include tests/update-status.mk' >> "$package_root/Makefile"
mapfile -t rollback_sources < <(find %{_builddir}/uke-control-2.8.1/work -type f -path '*/src/main.cpp')
test ${#rollback_sources[@]} = 1
rollback_root=${rollback_sources[0]%/src/main.cpp}
tar -xJf %{SOURCE6} -C "$rollback_root"
(
cd "%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1"
sha256sum --check --strict %{SOURCE8}
tar -xzf %{SOURCE7}
bash packaging/merge-speech-catalog.sh packaging/microphone-catalog-template.cpp src/client-catalog.cpp
printf '\ninclude packaging/microphone-speech.mk\n' >> Makefile
)

tar -xJf %{SOURCE9} -C %{_builddir}
(
mkdir -p "%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration"
cd '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration'
rm -rf 'uke-boot-integration-1.8.102'
/usr/bin/rpmuncompress -x '%{_builddir}/uke-boot-integration-1.8.102/inputs/uke-boot-integration/uke-boot-integration-1.8.102.tar.xz'
STATUS=$?
if [ $STATUS -ne 0 ]; then
  exit $STATUS
fi
cd 'uke-boot-integration-1.8.102'
/usr/bin/chmod -Rf a+rX,u+w,g-w,o-w .

cp touch-runtime/legacy/src/upstream/nt36532-thp/LICENSE THP-LICENSE

)


mkdir -p '%{_builddir}/uke-control-2.8.1/o82-source/'
tar -xJf %{SOURCE19} -C '%{_builddir}/uke-control-2.8.1/o82-source/'

(
mkdir -p '%{_builddir}/uke-control-2.8.1/o82-build/'
cd '%{_builddir}/uke-control-2.8.1/o82-build/'
cp %{_builddir}/uke-control-2.8.1/o82-source/o82-color-profile.cpp .
cp %{_builddir}/uke-control-2.8.1/o82-source/O82-COLOR-PROFILE.md .
cp %{_builddir}/uke-control-2.8.1/o82-source/LICENSE .
cp %{_builddir}/uke-control-2.8.1/o82-source/uke-o82-hdr-format.h .
cp %{_builddir}/uke-control-2.8.1/o82-source/o82-hdr-edid-contract.cpp .
cp %{_builddir}/uke-control-2.8.1/o82-source/o82-regdma.h .
cp %{_builddir}/uke-control-2.8.1/o82-source/o82-color-firmware.h .
cp %{_builddir}/uke-control-2.8.1/o82-source/o82-gamut-grid-contract.cpp .
cp %{_builddir}/uke-control-2.8.1/o82-source/o82-color-before-grid.cpp .
cp %{_builddir}/uke-control-2.8.1/o82-source/o82-sixzone-format.h %{_builddir}/uke-control-2.8.1/o82-source/o82-sixzone.h %{_builddir}/uke-control-2.8.1/o82-source/o82-sixzone-payload-contract.cpp %{_builddir}/uke-control-2.8.1/o82-source/o82-sixzone-contract.cpp .
cp %{_builddir}/uke-control-2.8.1/o82-source/o82-hsic.h %{_builddir}/uke-control-2.8.1/o82-source/o82-hsic-format.h %{_builddir}/uke-control-2.8.1/o82-source/o82-hsic-payload-contract.cpp %{_builddir}/uke-control-2.8.1/o82-source/o82-hsic-contract.cpp .
cp %{_builddir}/uke-control-2.8.1/o82-source/o82-memory-format.h %{_builddir}/uke-control-2.8.1/o82-source/o82-memory-color.h .
cp %{_builddir}/uke-control-2.8.1/o82-source/GPL-2.0-only.txt .
cp %{_builddir}/uke-control-2.8.1/o82-source/o82-stock-profile.hpp %{_builddir}/uke-control-2.8.1/o82-source/o82-stock-profile-contract.cpp .
mkdir -p stock-profile
cp %{_builddir}/uke-control-2.8.1/o82-source/local.hpp %{_builddir}/uke-control-2.8.1/o82-source/oem-video.hpp stock-profile/
mkdir -p src/display tests
cp %{_builddir}/uke-control-2.8.1/o82-source/uke-o82-hdr-format.h %{_builddir}/uke-control-2.8.1/o82-source/o82-color-firmware.h %{_builddir}/uke-control-2.8.1/o82-source/dpu_o82_profiles.c %{_builddir}/uke-control-2.8.1/o82-source/dpu_o82_profiles.h src/display/
cp %{_builddir}/uke-control-2.8.1/o82-source/o82-sixzone-format.h %{_builddir}/uke-control-2.8.1/o82-source/o82-hsic-format.h src/display/
cp %{_builddir}/uke-control-2.8.1/o82-source/o82-memory-format.h src/display/
cp %{_builddir}/uke-control-2.8.1/o82-source/o82-profile-loader-contract.c %{_builddir}/uke-control-2.8.1/o82-source/o82-profile-loader-contract.sh tests/
cp %{_builddir}/uke-control-2.8.1/o82-source/o82-memory-payload-contract.cpp %{_builddir}/uke-control-2.8.1/o82-source/o82-memory-payload-contract.sh tests/
cp %{_builddir}/uke-control-2.8.1/o82-source/dpu_o82_lutbus.c %{_builddir}/uke-control-2.8.1/o82-source/dpu_o82_lutbus.h src/display/

)

mapfile -t version_headers < <(find %{_builddir}/uke-control-2.8.1/work -type f -path '*/src/version.hpp')
test ${#version_headers[@]} = 1
grep -Fxq 'inline constexpr const char* application_version="2.17.5";' %{SOURCE11}
sed 's/application_version="2\.17\.5"/application_version="%{uke_control_version}"/' %{SOURCE11} > "${version_headers[0]}"
grep -Fxq 'inline constexpr const char* application_version="%{uke_control_version}";' "${version_headers[0]}"
install -m644 %{SOURCE14} KERNEL-CONSOLIDATION.md
patch_stage=$(mktemp -d)
mkdir -p "$patch_stage/uke-boot/src" "$patch_stage/uke-boot/tests"
boot_root=%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102
cp "$boot_root/src/o82-private-color.hpp" "$patch_stage/uke-boot/src/"
cp "$boot_root/tests/o82-private-color.cpp" "$patch_stage/uke-boot/tests/"
cp "$boot_root/tests/managed-firmware.sh" "$patch_stage/uke-boot/tests/"
cp '%{_builddir}/uke-control-2.8.1/o82-build/o82-stock-profile.hpp' '%{_builddir}/uke-control-2.8.1/o82-build/o82-stock-profile-contract.cpp' "$patch_stage/"
patch --batch --fuzz=0 --dry-run -p1 -d "$patch_stage" < %{SOURCE18}
patch --batch --fuzz=0 -p1 -d "$patch_stage" < %{SOURCE18}
install -m644 "$patch_stage/uke-boot/src/o82-private-color.hpp" "$boot_root/src/"
install -m644 "$patch_stage/uke-boot/tests/o82-private-color.cpp" "$boot_root/tests/"
install -m644 "$patch_stage/uke-boot/tests/managed-firmware.sh" "$boot_root/tests/"
install -m644 "$patch_stage/o82-stock-profile.hpp" "$patch_stage/o82-stock-profile-contract.cpp" '%{_builddir}/uke-control-2.8.1/o82-build/'
install -m644 %{SOURCE17} "$boot_root/src/unstable-release.hpp"
install -m644 %{SOURCE17} '%{_builddir}/uke-control-2.8.1/o82-build/unstable-release.hpp'
find "$patch_stage" -depth -delete
cp '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/LICENSE' 'BOOT-RUNTIME-LICENSE'
cp '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/LICENSE.GPL-3.0' 'BOOT-RUNTIME-LICENSE.GPL-3.0'
cp '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/THP-LICENSE' 'BOOT-RUNTIME-THP-LICENSE'
cp '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/README.md' 'BOOT-RUNTIME-README.md'
cp '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/docs/BLUETOOTH.md' 'BOOT-RUNTIME-BLUETOOTH.md'
cp '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/docs/USB-TYPEC.md' 'BOOT-RUNTIME-USB-TYPEC.md'
cp '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/docs/NATIVE-POWER-PROFILES.md' 'BOOT-RUNTIME-NATIVE-POWER-PROFILES.md'
cp '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/docs/TOUCH-RUNTIME.md' 'BOOT-RUNTIME-TOUCH-RUNTIME.md'
cp '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/docs/SHUTDOWN-TRACE.md' 'BOOT-RUNTIME-SHUTDOWN-TRACE.md'
cp '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/docs/KERNEL-UPDATES.md' 'BOOT-RUNTIME-KERNEL-UPDATES.md'
cp '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/docs/USERDATA-AB.md' 'BOOT-RUNTIME-USERDATA-AB.md'
cp '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/docs/RTC-PERSISTENCE.md' 'BOOT-RUNTIME-RTC-PERSISTENCE.md'
cp '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/docs/MANAGED-FIRMWARE.md' 'BOOT-RUNTIME-MANAGED-FIRMWARE.md'
cp '%{_builddir}/uke-control-2.8.1/o82-build/LICENSE' O82-COLOR-LICENSE
cp '%{_builddir}/uke-control-2.8.1/o82-build/O82-COLOR-PROFILE.md' O82-COLOR-PROFILE.md

mkdir -p %{_builddir}/uke-control-session
tar -xJf %{SOURCE21} -C %{_builddir}/uke-control-session
mkdir -p %{_builddir}/uke-control-boot-health
tar -xJf %{SOURCE24} -C %{_builddir}/uke-control-boot-health
bash %{_builddir}/uke-control-boot-health/apply-boot-health-report.sh "$boot_root"
mkdir -p %{_builddir}/uke-control-critical-rollback
tar -xJf %{SOURCE27} -C %{_builddir}/uke-control-critical-rollback
mapfile -t critical_status < <(find %{_builddir}/uke-control-2.8.1/work -type f -path '*/src/update-status.cpp')
test ${#critical_status[@]} = 1
bash %{_builddir}/uke-control-critical-rollback/apply-critical-rollback.sh "$boot_root" "${critical_status[0]}"
mkdir -p %{_builddir}/uke-control-brightness
tar -xJf %{SOURCE30} -C %{_builddir}/uke-control-brightness
mapfile -t curve_main < <(find %{_builddir}/uke-control-2.8.1/work -type f -path '*/src/main.cpp')
test ${#curve_main[@]} = 1
curve_control=${curve_main[0]%/src/main.cpp}
printf 'a0301229ab438127f1c88f496fded02f93293366a3b6fc01a7f6abe47c7d9abd  %s/src/main.cpp
e629dbf9e1cc198e22bf3d8ee17745b3b9ac221686e947bd2b398c1ff2b4b1cc  %s/src/cli.cpp
' "$curve_control" "$curve_control" | sha256sum -c --strict --quiet -
git -C %{_builddir}/uke-control-brightness init -q
git -C "$curve_control" --git-dir %{_builddir}/uke-control-brightness/.git --work-tree "$curve_control" apply -p2 --check --whitespace=error %{_builddir}/uke-control-brightness/packaging/brightness-curve-cli.patch
git -C "$curve_control" --git-dir %{_builddir}/uke-control-brightness/.git --work-tree "$curve_control" apply -p2 --whitespace=error %{_builddir}/uke-control-brightness/packaging/brightness-curve-cli.patch
mkdir -p %{_builddir}/uke-control-speaker-overlay %{_builddir}/uke-control-speaker
tar -xJf %{SOURCE33} -C %{_builddir}/uke-control-speaker-overlay
tar -xzf %{SOURCE34} -C %{_builddir}/uke-control-speaker
git -C %{_builddir}/uke-control-speaker init -q
git -C %{_builddir}/uke-control-speaker apply --check --whitespace=error %{_builddir}/uke-control-speaker-overlay/packaging/speaker-runtime.patch
git -C %{_builddir}/uke-control-speaker apply --whitespace=error %{_builddir}/uke-control-speaker-overlay/packaging/speaker-runtime.patch
install -m644 %{_builddir}/uke-control-speaker-overlay/packaging/SPEAKER-RUNTIME-GPL-2.0 SPEAKER-RUNTIME-GPL-2.0
install -m644 %{_builddir}/uke-control-speaker/LICENSE SPEAKER-RUNTIME-ORIGINAL-LICENSE
mkdir -p %{_builddir}/uke-control-session-fixes
tar -xJf %{SOURCE37} -C %{_builddir}/uke-control-session-fixes
bash %{_builddir}/uke-control-session-fixes/packaging/apply-session-fixes.sh "$boot_root" %{_builddir}/uke-control-brightness
mkdir -p %{_builddir}/uke-control-nfc
tar -xJf %{SOURCE39} -C %{_builddir}/uke-control-nfc
install -m644 %{_builddir}/uke-control-nfc/nfc/LICENSE NFC-MIT-LICENSE
install -m644 %{_builddir}/uke-control-nfc/nfc/LICENSES/GPL-2.0-only.txt NFC-GPL-2.0-only.txt
install -m644 %{_builddir}/uke-control-nfc/nfc/LICENSES/Linux-syscall-note NFC-Linux-syscall-note
mkdir -p %{_builddir}/uke-control-charge
tar -xJf %{SOURCE47} -C %{_builddir}/uke-control-charge
bash %{_builddir}/uke-control-charge/packaging/apply-charge-overlay.sh "$curve_control" %{_builddir}/uke-control-charge
install -m644 %{_builddir}/uke-control-charge/CHARGE-CONSOLIDATION.md CHARGE-CONSOLIDATION.md
mkdir -p %{_builddir}/uke-control-charge-wait
tar -xJf %{SOURCE51} -C %{_builddir}/uke-control-charge-wait
bash %{_builddir}/uke-control-charge-wait/apply-charge-wait.sh %{_builddir}/uke-control-charge/runtime %{_builddir}/uke-control-charge-wait
install -m644 %{_builddir}/uke-control-charge-wait/CHARGE-WAIT.md CHARGE-WAIT.md
mkdir -p %{_builddir}/uke-control-battery/runtime %{_builddir}/uke-control-battery/overlay
tar -xJf %{SOURCE52} --strip-components=1 -C %{_builddir}/uke-control-battery/runtime
(cd %{_builddir}/uke-control-battery/runtime;sha256sum -c --strict --quiet SOURCE-SHA256SUMS)
(
cd %{_builddir}/uke-control-battery/runtime
git apply --check --whitespace=error %{SOURCE93}
git apply --whitespace=error %{SOURCE93}
sha256sum -c --strict --quiet %{SOURCE94}
)
tar -xJf %{SOURCE53} -C %{_builddir}/uke-control-battery/overlay
(cd %{_builddir}/uke-control-battery/overlay;sha256sum -c --strict --quiet SHA256SUMS)
install -m644 %{_builddir}/uke-control-battery/overlay/BATTERY-SERVICES.md BATTERY-SERVICES.md
mkdir -p %{_builddir}/uke-control-adaptive-overlay
tar -xJf %{SOURCE55} -C %{_builddir}/uke-control-adaptive-overlay
(cd %{_builddir}/uke-control-adaptive-overlay;sha256sum -c --strict --quiet SHA256SUMS)
bash %{_builddir}/uke-control-adaptive-overlay/prepare-adaptive-sources.sh %{_builddir}/uke-control-2.8.1 %{_builddir}/uke-control-adaptive %{_builddir}/uke-control-adaptive-overlay/adaptive-services.json
printf '%%s  %%s\n' 4a3421c2dd903e397bcfab1469b7a911e2d085aceb6da6711c82d1a9879d8ada %{SOURCE147} | sha256sum -c --strict --quiet -
tar -xJf %{SOURCE147} -C %{_builddir}/uke-control-adaptive
(cd %{_builddir}/uke-control-adaptive/adreno-rust; sha256sum -c --strict --quiet SHA256SUMS)
echo 9c196b91fe71e479743d991c81ab3595b74c101098fb388979cbe995f41635a1 "%{SOURCE152}" | sha256sum -c --strict
install -m644 %{SOURCE125} %{_builddir}/uke-control-adaptive/runtime/packaging/61-uke-display-ddc.rules
install -m644 %{_builddir}/uke-control-adaptive-overlay/ADAPTIVE-SERVICES.md ADAPTIVE-SERVICES.md
mkdir -p %{_builddir}/uke-control-ssc-overlay
tar -xJf %{SOURCE56} -C %{_builddir}/uke-control-ssc-overlay
(cd %{_builddir}/uke-control-ssc-overlay;sha256sum -c --strict --quiet SHA256SUMS)
ssc=%{_builddir}/uke-control-ssc-overlay
mkdir "$ssc/legacy"
tar -xzf "$ssc/inputs/hexagonrpc-510c87e5.tar.gz" -C "$ssc/legacy" --strip-components=1
(cd "$ssc/legacy";for change in ../inputs/000*.patch;do patch -p1 < "$change";done)
mkdir "$ssc/qualified" "$ssc/qualified/files" "$ssc/qualified/session"
tar -xJf %{SOURCE57} -C "$ssc/qualified" --strip-components=1
tar -xJf %{SOURCE58} -C "$ssc/qualified/files" --strip-components=1
tar -xJf %{SOURCE59} -C "$ssc/qualified/session" --strip-components=1
for directory in "$ssc/qualified" "$ssc/qualified/files" "$ssc/qualified/session";do
 (cd "$directory";sha256sum -c --strict --quiet SHA256SUMS)
done
install -m644 "$ssc/SSC-SERVICES.md" SSC-SERVICES.md

closed_cover=%{_builddir}/uke-control-closed-cover-health
mkdir "$closed_cover"
tar -xJf %{SOURCE63} -C "$closed_cover"
(cd "$closed_cover";sha256sum -c --strict --quiet SHA256SUMS)
printf '%%s  %%s\n' '4bdb285fddd5ce58bb2264640582a03260cda328a0dbe9baf403b24d80e71cb7' '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/src/userdata-update.hpp' | sha256sum -c --strict --quiet -
bash "$closed_cover/uke-control/packaging/apply-closed-cover-health.sh" '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102' "$closed_cover/uke-boot"
printf '%%s  %%s\n' '087a01db8a0e6981feea3a874dbe941601c6bc373ce4e27db294470b686d27b0' '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/src/userdata-update.hpp' | sha256sum -c --strict --quiet -

# UKE_RGB_CHARGE_PREP_BEGIN
(
rgb_root="%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1"
cd "$rgb_root"
jq -r '.files[]|.before_sha256+"  "+.path' %{SOURCE67} | sha256sum -c --strict --quiet -
printf '%s  %s\n' "$(jq -er .patch_sha256 %{SOURCE67})" %{SOURCE66} | sha256sum -c --strict --quiet -
patch -p1 --fuzz=0 --forward --dry-run -i %{SOURCE66}
patch -p1 --fuzz=0 --forward -i %{SOURCE66}
jq -r '.files[]|.after_sha256+"  "+.path' %{SOURCE67} | sha256sum -c --strict --quiet -
)
# UKE_RGB_CHARGE_PREP_END
# UKE_USB_API_OUTPUT_PREP_BEGIN
(
usb_root="%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1"
usb_before=$(mktemp -d)
trap 'find "$usb_before" -depth -delete' EXIT
cd "$usb_root"
cp --parents src/backend.cpp src/usb-request.cpp "$usb_before/"
printf '%s  %s\n' "$(jq -er .patch_sha256 %{SOURCE69})" %{SOURCE68} | sha256sum -c --strict --quiet -
patch -p1 --fuzz=0 --forward --dry-run -i %{SOURCE68}
patch -p1 --fuzz=0 --forward -i %{SOURCE68}
mkdir "$usb_before/inverse"
cp --parents src/backend.cpp src/usb-request.cpp "$usb_before/inverse/"
(cd "$usb_before/inverse";patch -p1 --fuzz=0 --reverse -i %{SOURCE68})
cmp "$usb_before/src/backend.cpp" "$usb_before/inverse/src/backend.cpp"
cmp "$usb_before/src/usb-request.cpp" "$usb_before/inverse/src/usb-request.cpp"
)
# UKE_USB_API_OUTPUT_PREP_END
# UKE_BOOT_IDENTITY22_PREP_BEGIN
(
cd "%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102"
printf 'e0dced833f7f93624df04a7519eae34a3becb97fdd022906796b609df6bcef71  src/boot-status.cpp\n60bf5d118bc5fc88629358118aafd3aa17dc98824ce3589f1214c94a0d719192  src/unstable-release.hpp\n' | sha256sum -c --strict --quiet -
boot_before=$(mktemp -d)
trap 'find "$boot_before" -depth -delete' EXIT
cp --parents src/boot-status.cpp tests/boot-status.sh "$boot_before/"
patch -p1 --fuzz=0 --forward --dry-run -i %{SOURCE72}
patch -p1 --fuzz=0 --forward -i %{SOURCE72}
printf '92089693d0373683a64238c88be8989588faf0909a02c1737963d392d206e394  src/boot-status.cpp\n' | sha256sum -c --strict --quiet -
mkdir "$boot_before/inverse"
cp --parents src/boot-status.cpp tests/boot-status.sh "$boot_before/inverse/"
(cd "$boot_before/inverse";patch -p1 --fuzz=0 --reverse -i %{SOURCE72})
cmp "$boot_before/src/boot-status.cpp" "$boot_before/inverse/src/boot-status.cpp"
cmp "$boot_before/tests/boot-status.sh" "$boot_before/inverse/tests/boot-status.sh"
)
# UKE_BOOT_IDENTITY22_PREP_END
# UKE_SETUP_CDC23_PREP_BEGIN
(
overlay=%{_builddir}/uke-control-setup-cdc
mkdir "$overlay"
tar -xJf %{SOURCE74} -C "$overlay"
(cd "$overlay";sha256sum -c --strict --quiet SHA256SUMS)
printf '%s  %s\n' "$(jq -er .native_proof.sha256 %{SOURCE76})" %{SOURCE75} | sha256sum -c --strict --quiet -
mkdir "$overlay/proof"
rpm2cpio %{SOURCE75} | (cd "$overlay/proof";cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
proof="$overlay/proof/usr/share/uke-control-setup-source-check"
test "$(grep -c '^PASS: actual setup policy' "$proof/native-results.txt")" = 4
(cd "$overlay";awk '$2~/^(src\/setup-cdc\.(cpp|hpp)|tests\/setup-cdc\.(cpp|sh))$/' "$proof/qualified-source.sha256" > qualified-new-source.sha256;test "$(wc -l < qualified-new-source.sha256)" = 4;sha256sum -c --strict --quiet qualified-new-source.sha256)
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
bash "$overlay/packaging/apply-setup-cdc.sh" "$control" "$overlay"
)
# UKE_SETUP_CDC23_PREP_END
# UKE_SUPER_BOOT24_PREP_BEGIN
(
overlay=%{_builddir}/uke-control-super-boot
mkdir "$overlay"
tar -xJf %{SOURCE77} -C "$overlay"
(cd "$overlay";sha256sum -c --strict --quiet SHA256SUMS)
boot=%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102
bash "$overlay/apply.sh" "$boot" "$overlay"
)
# UKE_SUPER_BOOT24_PREP_END
# UKE_SUPER_SWAP25_PREP_BEGIN
(
overlay=%{_builddir}/uke-control-super-swap
mkdir "$overlay"
tar -xJf %{SOURCE79} -C "$overlay"
(cd "$overlay";sha256sum -c --strict --quiet SHA256SUMS)
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
bash "$overlay/apply.sh" "$control" "$overlay"
)
# UKE_SUPER_SWAP25_PREP_END
# UKE_BOOT_STARTUP26_PREP_BEGIN
(
overlay=%{_builddir}/uke-control-boot-startup
mkdir "$overlay"
tar -xJf %{SOURCE81} -C "$overlay"
(cd "$overlay";sha256sum -c --strict --quiet SHA256SUMS)
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
bash "$overlay/apply.sh" "$control" "$overlay"
)
# UKE_BOOT_STARTUP26_PREP_END
# UKE_FACTORY_INPUTS27_PREP_BEGIN
(
overlay=%{_builddir}/uke-control-factory-inputs
mkdir "$overlay"
tar -xJf %{SOURCE83} -C "$overlay"
(cd "$overlay";sha256sum -c --strict --quiet SHA256SUMS)
boot=%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102
color=%{_builddir}/uke-control-2.8.1/o82-build
bash "$overlay/apply.sh" "$boot" "$color" "$overlay"
)
# UKE_FACTORY_INPUTS27_PREP_END
# UKE_SWAP_READY28_PREP_BEGIN
(
overlay=%{_builddir}/uke-control-swap-ready
mkdir "$overlay"
tar -xJf %{SOURCE85} -C "$overlay"
(cd "$overlay";sha256sum -c --strict --quiet SHA256SUMS)
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
bash "$overlay/apply.sh" "$control" "$overlay"
)
# UKE_SWAP_READY28_PREP_END
# UKE_UKECTL29_PREP_BEGIN
(
overlay=%{_builddir}/uke-control-ukectl29
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
mkdir "$overlay"
tar -xJf %{SOURCE87} -C "$overlay"
(cd "$overlay"; sha256sum --check --strict --quiet SHA256SUMS)
bash "$overlay/apply.sh" "$control" "$overlay"
)
# UKE_UKECTL29_PREP_END
# UKE_ROOT_CAPACITY54_PREP_BEGIN
(
set -Eeuo pipefail
root_capacity=%{_builddir}/uke-control-root-capacity54
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
printf '%%s  %%s\n' 6250a0775b8c23f40a5c042cf3f203a8f853af85d388b74cdd8e69131318e232 %{SOURCE115} | sha256sum -c --strict --quiet -
mkdir "$root_capacity"
tar -xJf %{SOURCE115} -C "$root_capacity"
(cd "$root_capacity"; sha256sum -c --strict --quiet SHA256SUMS)
(cd "$control"; sha256sum -c --strict --quiet "$root_capacity/parent.sha256")
install -m644 "$root_capacity/ukectl.cpp" "$root_capacity/root-capacity.hpp" "$control/src/"
install -m644 "$root_capacity/root-capacity.sh" "$control/tests/root-capacity.sh"
)
# UKE_ROOT_CAPACITY54_PREP_END
# UKE_PIDFD30_PREP_BEGIN
(
overlay=%{_builddir}/uke-control-pidfd30
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
mkdir "$overlay"
tar -xJf %{SOURCE88} -C "$overlay"
(cd "$overlay"; sha256sum --check --strict --quiet SHA256SUMS)
cd "$control"
printf '%%s  %%s\n' d8b826c3436634509f8eff4f174a87d18ed57b7469725ee88e1cdc04c6a82d16 src/backend.cpp | sha256sum -c --strict
cp src/backend.cpp "$overlay/original.cpp"
patch -p1 --fuzz=0 --forward -i "$overlay/pidfd-wait.patch"
printf '%%s  %%s\n' f246cc5b94ecc22a145f572811f4420a47b9b420b00ac020562f5697e13f997c src/backend.cpp | sha256sum -c --strict
cp src/backend.cpp "$overlay/rollback.cpp"
patch --reverse --fuzz=0 "$overlay/rollback.cpp" -i "$overlay/pidfd-wait.patch"
cmp "$overlay/original.cpp" "$overlay/rollback.cpp"
install -m644 "$overlay/tests/execute.cpp" "$overlay/tests/execute-pidfd.sh" tests/
)
# UKE_PIDFD30_PREP_END
# UKE_USB_RECOVERY31_PREP_BEGIN
(
overlay=%{_builddir}/uke-usb-recovery31
boot=%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102
mkdir "$overlay"
tar -xJf %{SOURCE89} -C "$overlay"
cd "$overlay"
printf '%%s  %%s\n' bae96b3821b7fb9e1274d7e69d9615d6bf1567e155adc14df6491f00871ce967 qualification.rpm | sha256sum -c --strict
rpm2cpio qualification.rpm | cpio -i --quiet --to-stdout './usr/share/uke-usb-recovery-source-check/SHA256SUMS' > qualified.sha256
sha256sum --check --strict --quiet qualified.sha256

cd "$boot"
printf '%%s\n' \
    '83162bae7929c921c71c630d81c787d5ac866d1916662c21a86ce3783d9129b9  src/uke-usb-network.sh' \
    '2ff2df33b27b740b50a2cfece92497a802960140781d0cf8f9a0175ba8cc789f  tests/usb-auto.sh' \
    '0830308aab2435bcb93c8cec9e15dd2ca9a3b0dfd87e8d16585cd5e135dca1e7  tests/usb-ownership.sh' | sha256sum -c --strict
install -m755 "$overlay/src/uke-usb-network.sh" src/uke-usb-network.sh
install -m644 "$overlay/tests/usb-auto.sh" "$overlay/tests/usb-ownership.sh" tests/
)
# UKE_USB_RECOVERY31_PREP_END
# UKE_ACM_LOCAL_TTY_TEARDOWN_BEGIN
(
boot=%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102
cd "$boot"
printf '%%s\n' 'e8d6eca75552e0985eaade475a9e56aa9a7d4b4c8fa237aa3703eb68598c2cf7  src/uke-usb-network.sh' | sha256sum -c --strict
patch -p1 --batch --fuzz=0 --forward -i %{SOURCE139}
printf '%%s\n' 'fc5230f2b2d910198ebdf6ce84f45b9b080bc7f3f96adceffec5d925c65ec036  src/uke-usb-network.sh' | sha256sum -c --strict
patch -p1 --batch --fuzz=0 --forward -i %{SOURCE141}
printf '%%s\n' 'f8817b9774881f569ab1b5c6b0a209d0e0fd24c6a1927b1a6dffa3d23cb31b80  src/uke-usb-network.sh' | sha256sum -c --strict
bash %{SOURCE140} "$PWD/src/uke-usb-network.sh"
)
# UKE_ACM_LOCAL_TTY_TEARDOWN_END
(
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
cd "$control"
sha256sum --check --strict --quiet %{SOURCE91}
patch -p1 --batch --fuzz=0 --forward -i %{SOURCE90}
sha256sum --check --strict --quiet %{SOURCE92}
)

(
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
overlay=%{_builddir}/uke-control-swap-ready
cd "$control"
install -m644 "$overlay/tests/swap-ready.sh" tests/swap-ready.sh
sha256sum -c --strict --quiet %{SOURCE96}
git apply --check --whitespace=error %{SOURCE95}
git apply --whitespace=error %{SOURCE95}
sha256sum -c --strict --quiet %{SOURCE97}
install -m644 tests/swap-ready.sh "$overlay/tests/swap-ready.sh"
)

(
inventory=%{_builddir}/uke-control-inventory61
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
mkdir "$inventory"
cd "$control"
printf '%%s  %%s\n' \
    0c0050328b79a57c3de337654fd95e67b87c1eae87d25d2939205b4b855eac6b src/backend.cpp \
    06767ad4cd4a0cb57af42f5dede50dfca2378a5e9230567a1ad742d2287b82a9 %{SOURCE119} \
    4202d0ebe290fb6048f6b97bf571d18ce797a94148c7cc586672f4607227c0ae %{SOURCE120} \
    d601a242d3448fe90686d2025abedb3d404c4814f5c1005ce11b0be1d3044c3a %{SOURCE121} | sha256sum -c --strict
cp src/backend.cpp "$inventory/original.cpp"
git apply --check --whitespace=error %{SOURCE119}
git apply --whitespace=error %{SOURCE119}
printf '%%s  %%s\n' 353e97180d17689d6a0c4602479347cd14a6d777269b11cc22ab5480bd0251a2 src/backend.cpp | sha256sum -c --strict
git apply --reverse --check %{SOURCE119}
)



# Keep the signed logical-swap archive intact before applying this scan change.
(
cd %{_builddir}/uke-control-super-swap/runtime
printf '%s  %s\n' c3e5b06fc7c0279d7f8193142524b4fe8f3b2f6ba6ef221cf2fa65bc01183faa select-uke-super.sh f7befbd38fb8d4cc95bba0761c0010019e7a6697fc6f09ddff994984aa4c477f %{SOURCE108} | sha256sum -c --strict --quiet -
patch --batch --fuzz=0 --forward -p1 -i %{SOURCE108}
printf '%s  %s\n' 485bb45445c94278dd46ad61e81822ccfaf5cc71f5913ab320886bacf8fa34be select-uke-super.sh | sha256sum -c --strict --quiet -
bash -n select-uke-super.sh
patch --batch --fuzz=0 --reverse --dry-run -p1 -i %{SOURCE108}
)

(
cd "%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1"
git apply --check --whitespace=error %{SOURCE109}
git apply --whitespace=error %{SOURCE109}
git apply --reverse --check %{SOURCE109}
)

(
cd "%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1"
git apply --check --whitespace=error %{SOURCE111}
git apply --whitespace=error %{SOURCE111}
git apply --reverse --check %{SOURCE111}
)

(
cd %{_builddir}/uke-control-super-swap/runtime
printf '%%s  %%s\n' bba8fb5baec86e722dde1f9381e281137b22ef561e06e022e12ef333366f877c inspect-fastboot-super.sh ffc6a46c3cb6269a35d877ca1905e8f0757698ff54fe4baee3a2e88ee823c15a map-fastboot-swap.sh a91f3894097ef032b4e2c239665155d3a75972d4587a29c3dc5a5fb3d9decbc9 %{SOURCE113} | sha256sum -c --strict --quiet -
patch --batch --fuzz=0 --forward --dry-run -p1 -i %{SOURCE113}
patch --batch --fuzz=0 --forward -p1 -i %{SOURCE113}
printf '%%s  %%s\n' dc66f034081b1ffd6455762986df1f1cccfcf222e8bb7517673368320723280b inspect-fastboot-super.sh c91392a01b5e84c19e08fd14484f797c86ff137e03ef04707916205bca02f88c map-fastboot-swap.sh | sha256sum -c --strict --quiet -
bash -n inspect-fastboot-super.sh
bash -n map-fastboot-swap.sh
patch --batch --fuzz=0 --reverse --dry-run -p1 -i %{SOURCE113}
)

# Preserve all earlier signed source layers before replacing the second liblp parse.
(
cd %{_builddir}/uke-control-super-swap/runtime
printf '%%s  %%s\n' c91392a01b5e84c19e08fd14484f797c86ff137e03ef04707916205bca02f88c map-fastboot-swap.sh 684a2e4f92d085446a13413ee513fbd672260aab1ff71c2c7b9fd1d8bf1b2a62 %{SOURCE114} | sha256sum -c --strict --quiet -
patch --batch --fuzz=0 --forward --dry-run -p1 -i %{SOURCE114}
patch --batch --fuzz=0 --forward -p1 -i %{SOURCE114}
printf '%%s  %%s\n' 2683f31a971aba0d39fbe626486f2e001d73e918806af18684c7983493446dd4 map-fastboot-swap.sh | sha256sum -c --strict --quiet -
bash -n map-fastboot-swap.sh
patch --batch --fuzz=0 --reverse --dry-run -p1 -i %{SOURCE114}
)

# Match the signed source-qualified single swap probe.
(
cd %{_builddir}/uke-control-super-swap/runtime
printf '%%s  %%s\n' 97bfbec189c8b72b5af53a4f183c790814005e152b3f3695eb7ac2f44b42342e %{SOURCE117} | sha256sum -c --strict -
receipt=$(rpm2cpio %{SOURCE117} | cpio -i --quiet --to-stdout ./usr/share/uke-kernel-migration-check/swap-signature-once/qualification.txt)
grep -Fxq 'Real blkid accepts the expected swap signature, rejects wrong/unformatted images, and the actual shell block rejects all malformed replies.' <<< "$receipt"
printf '%%s  %%s\n' 2683f31a971aba0d39fbe626486f2e001d73e918806af18684c7983493446dd4 map-fastboot-swap.sh 07fe289ef11838254fef47c810c7df2cd4a5047a81bb0ae53588766c1aee6818 %{SOURCE116} | sha256sum -c --strict -
patch --batch --fuzz=0 --forward --dry-run -p1 -i %{SOURCE116}
patch --batch --fuzz=0 --forward -p1 -i %{SOURCE116}
printf '%%s  %%s\n' 051c5cbbf729d93a7aa994cd07e275953b0471f4021e7689ad440d1ab72c09f6 map-fastboot-swap.sh | sha256sum -c --strict -
bash -n map-fastboot-swap.sh
patch --batch --fuzz=0 --reverse --dry-run -p1 -i %{SOURCE116}
)


(
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
cd "$control"
sha256sum -c --strict <<'UKE_HANDOFF_BEFORE'
2bc08fb4a2482435d7969f8a5def1e3fd9775828b32ecb53b41a02b21a9c10a5  Makefile
6c3fd034e890ad7b48655cff4386d82ff99bf9124a4bc4e61499639eb44dae43  src/main.cpp
1a6877e3ab774f4c925373fed1802907171f5c402fc6ba4199bc1b9f1c7143e1  %{SOURCE122}
UKE_HANDOFF_BEFORE
git apply --check --whitespace=error %{SOURCE122}
git apply --whitespace=error %{SOURCE122}
sha256sum -c --strict <<'UKE_HANDOFF_AFTER'
ef8b526e262cab8d4a4427834d15901f1f8aaaf2378d8663fb0379531d3fd039  Makefile
46300e3b6c33f826147be714c0e7850186974935f3a226a0bac6aaf16b43d06d  src/main.cpp
0d1c5d752f35379eb0d0257c716dad9c464efd4962e69138269bab92f705cf51  src/plymouth-handoff.cpp
01ae6d0bd4657a2bc15a9153c79938ea56ea311e47e72c5524258415091880f7  src/plymouth-handoff.hpp
0c80b830ba5c8d3d078b4b4c182528bd036da8e3452ad7558df9137b9556849c  src/plymouth-handoff-sequence.hpp
cfdaae32fef68923b6ce59f2a9e7acb4f8ece3fb10bf9d1901253e4615bf88e3  tests/plymouth-handoff.cpp
e0690cebc430bfe9c354b8e333c9969e2c2b9900ec3f865f1b6345c90f031d7d  packaging/50-uke-display-handoff.conf
1afcc69f62c7e74123ec54f080896902df9b3d9b6cc0961a79a800371221dd7d  packaging/50-uke-display-handoff-wait.conf
UKE_HANDOFF_AFTER
git apply --reverse --check %{SOURCE122}
)

(
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
cvt_overlay=%{_builddir}/uke-control-display-cvt
echo 6dcf9e7fc571428f6ab2dae9b47e3e897094978fca6147aeeabd246babf61d63  "%{SOURCE126}" | sha256sum -c --strict
mkdir "$cvt_overlay"
tar -xJf %{SOURCE126} -C "$cvt_overlay"
(cd "$cvt_overlay"; sha256sum -c --strict SHA256SUMS)
bash "$cvt_overlay/apply.sh" "$control" "$cvt_overlay"
)

(
boot=%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102
cd "$boot"
echo e66dc4f94208e50205a265e1a11dc299f4f7670dea25ef56eeb9dc8b405d8137  "%{SOURCE127}" | sha256sum -c --strict
git apply --check --whitespace=error %{SOURCE127}
git apply --whitespace=error %{SOURCE127}
)

(
boot=%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102
notice=%{_builddir}/uke-control-boot-notify
echo 0d980ee45cbc919ea90a549df0da0fbfcf048786b47ba1830bd1b53545a5ba9a  "%{SOURCE129}" | sha256sum -c --strict
mkdir "$notice"
tar -xJf "%{SOURCE129}" -C "$notice"
(cd "$notice"; sha256sum -c --strict SHA256SUMS)
)
(
dock=%{_builddir}/uke-control-display-dock
echo d07cb0f74caf5de6fc8f136959789d3df967420134e9c80a6a244020fd356a36  "%{SOURCE130}" | sha256sum -c --strict
mkdir "$dock"
tar -xJf "%{SOURCE130}" -C "$dock"
(cd "$dock"; sha256sum -c --strict SHA256SUMS)
)
(
cd %{_builddir}
echo 7d436b50f06792a3a8362d10e4e8cfc072989b8f85b1908b39340a6eb00f1e0d "%{SOURCE231}" | sha256sum -c --strict
git apply --check --whitespace=error "%{SOURCE231}"
git apply --whitespace=error "%{SOURCE231}"
echo d505e5355b22f117a8a78be205d56b8fa3953e5ec5d3e8503e36908d9b815e27 "%{SOURCE232}" | sha256sum -c --strict
git apply --check --whitespace=error "%{SOURCE232}"
git apply --whitespace=error "%{SOURCE232}"
echo cca7e70b83a004a79c0d511ce40cacac213feb1ce2a4b823b331f3b18d58fcf0 "%{SOURCE233}" | sha256sum -c --strict
git apply --check --whitespace=error "%{SOURCE233}"
git apply --whitespace=error "%{SOURCE233}"
echo 95c93dbf362d2568be3c077cc1f6c91d635514a16082a28220960938e70df213 "%{SOURCE234}" | sha256sum -c --strict
git apply --check --whitespace=error "%{SOURCE234}"
git apply --whitespace=error "%{SOURCE234}"
echo 71eec5c1acf09f91fa7444abf452e7bbe3f25e5145a2359895c5c6c19f67638b "%{SOURCE235}" | sha256sum -c --strict
git apply --check --whitespace=error "%{SOURCE235}"
git apply --whitespace=error "%{SOURCE235}"
echo 1d1befc15cf90095458b59efb51dfd8958ce2043b52df55b246069a0af0f9d32 "%{SOURCE236}" | sha256sum -c --strict
git apply --check --whitespace=error "%{SOURCE236}"
git apply --whitespace=error "%{SOURCE236}"
echo a54cc408e91025a9b000f1c27b1b6a3139c65dc2bf1a5b462c0a1f5f4f3c3df5 "%{SOURCE238}" | sha256sum -c --strict
git apply --check --whitespace=error "%{SOURCE238}"
git apply --whitespace=error "%{SOURCE238}"
echo 693f357e30063932fd18aaff16f47107faad729b214a28bf7084cfd6b795423c "%{SOURCE239}" | sha256sum -c --strict
git apply --check --whitespace=error "%{SOURCE239}"
git apply --whitespace=error "%{SOURCE239}"
)
%build
make -C %{_builddir}/uke-face-unlock %{?_smp_mflags} CXXFLAGS='%{optflags} -std=c++20 -Wall -Wextra -Wpedantic -Werror' LDFLAGS='%{build_ldflags}'
(
    cd %{_builddir}/uke-mi-fc2
    g++ %{build_cxxflags} -std=c++20 -Wall -Wextra -Werror \
        authenticator-fuse.cpp %{build_ldflags} -o uke-mi-fc2-fuse
    g++ %{build_cxxflags} -std=c++20 -Wall -Wextra -Werror \
        mi-fc2-launch.cpp %{build_ldflags} -lcrypto -o uke-mi-fc2-launch
)
(
cd %{_builddir}/media-runtime/color
g++ -std=c++20 %{optflags} -UNDEBUG -Wall -Wextra -Werror o82-color-profile.cpp $(pkg-config --cflags --libs json-c lcms2 openssl) %{build_ldflags} -o o82-factory-profile
)
%{__cxx} %{build_cxxflags} -std=c++20 -Wall -Wextra -Werror %{SOURCE181} %{build_ldflags} -o %{_builddir}/uke-psi-background
echo 9f0f1e39ef164ac62c88a788d0aad6c850cd90dc7dc50ceeead6e8d398c201a0 "%{SOURCE155}" | sha256sum -c --strict
echo 86094cb500b74e4fabbbc4ce45d6982cac6c265e02346d033f82634d11801c68 "%{SOURCE156}" | sha256sum -c --strict
echo 5ee39ea1bda8b54f007a09bdf46e6590db7cb64c10fe49c70a40f8da5c896bd1 "%{SOURCE157}" | sha256sum -c --strict
echo cf779090996b5be4d7abc6f153582a9775b701aefe5b14d77a86c1aded617401 "%{SOURCE158}" | sha256sum -c --strict
rustc --edition=2021 --crate-type=cdylib -C opt-level=2 -C panic=abort %{SOURCE155} -o %{_builddir}/libwireplumber-module-uke-microphone-policy.so
echo 89ec9adee0719bce5bf171cdd6e2b055a8cc2594180b4188b52ce454a51cb3d7 "%{SOURCE153}" | sha256sum -c --strict
echo 27f2abd702b1137c6258d3de997b1bcc08c86cec12d5a6d5a8e87ebdbc8b6286 "%{SOURCE154}" | sha256sum -c --strict
export UKE_SPAWN_COMPAT_OBJECT="%{_builddir}/uke-posix-spawn.o"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="%{_builddir}/uke-posix-spawn-linker"
rustc --edition=2021 --crate-type=lib --emit=obj -C panic=abort -C opt-level=2 -C relocation-model=pic -o "$UKE_SPAWN_COMPAT_OBJECT" "%{SOURCE153}"
install -m755 "%{SOURCE154}" "$CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER"
(
    cd %{_builddir}/uke-cdsp-normal-firmware
    bash inputs/check.sh "$PWD/inputs" "$PWD/qualification.txt"
)
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
bash %{SOURCE121} %{_builddir}/uke-control-inventory61/original.cpp "$control/src/backend.cpp" %{SOURCE120}
# UKE_PIDFD30_BUILD_BEGIN
(
overlay=%{_builddir}/uke-control-pidfd30
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
bash "$control/tests/execute-pidfd.sh" "$overlay/original.cpp" "$control/src/backend.cpp" "$control/tests"
)
# UKE_PIDFD30_BUILD_END
# UKE_UKECTL29_NATIVE_BEGIN
(
overlay=%{_builddir}/uke-control-ukectl29
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
for check in swap-ready bus-idle-wait; do
    if ! bash "$overlay/tests/$check.sh" "$control" > "$overlay/$check.txt" 2>&1; then
        tail -n 100 "$overlay/$check.txt"
        exit 1
    fi
    test "$(grep -c '^PASS: actual ' "$overlay/$check.txt")" = 4
    cat "$overlay/$check.txt"
done
)
# UKE_UKECTL29_NATIVE_END
# UKE_SWAP_READY28_BUILD_BEGIN
(
overlay=%{_builddir}/uke-control-swap-ready
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
if ! bash "$overlay/tests/swap-ready.sh" "$control" > "$overlay/results.txt" 2>&1;then tail -n 100 "$overlay/results.txt";exit 1;fi
cat "$overlay/results.txt"
test "$(grep -c '^PASS: actual swap startup' "$overlay/results.txt")" = 4
test "$(grep -c '^PASS: existing logical swap' "$overlay/results.txt")" = 4
)
# UKE_SWAP_READY28_BUILD_END
# UKE_FACTORY_INPUTS27_BUILD_BEGIN
(
overlay=%{_builddir}/uke-control-factory-inputs
boot=%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102
color=%{_builddir}/uke-control-2.8.1/o82-build
if ! bash "$overlay/tests/factory-input.sh" "$boot" "$color" "$overlay" > "$overlay/results.txt" 2>&1;then tail -n 100 "$overlay/results.txt";exit 1;fi
cat "$overlay/results.txt"
test "$(grep -c '^PASS: actual factory input:' "$overlay/results.txt")" = 8
)
# UKE_FACTORY_INPUTS27_BUILD_END
# UKE_BOOT_STARTUP26_BUILD_BEGIN
(
overlay=%{_builddir}/uke-control-boot-startup
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
for check in boot-lock setup-cdc super-swap;do
 if ! bash "$control/tests/$check.sh" "$control" > "$overlay/$check-results.txt" 2>&1;then tail -n 100 "$overlay/$check-results.txt";exit 1;fi
 cat "$overlay/$check-results.txt"
 test "$(grep -c '^PASS: actual ' "$overlay/$check-results.txt")" = 4
done
)
# UKE_BOOT_STARTUP26_BUILD_END
# UKE_SUPER_SWAP25_BUILD_BEGIN
(
overlay=%{_builddir}/uke-control-super-swap
control=%{_builddir}/uke-control-boot-startup/legacy
for check in super-swap setup-cdc;do
 if ! bash "$control/tests/$check.sh" "$control" > "$overlay/$check-results.txt" 2>&1;then tail -n 100 "$overlay/$check-results.txt";exit 1;fi
 cat "$overlay/$check-results.txt"
 test "$(grep -c '^PASS: actual ' "$overlay/$check-results.txt")" = 4
done
)
# UKE_SUPER_SWAP25_BUILD_END
# UKE_SUPER_BOOT24_BUILD_BEGIN
(
overlay=%{_builddir}/uke-control-super-boot
boot=%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102
# Keep the previous source seal before applying the incremental boot view.
(
cd "$boot"
sha256sum -c --strict --quiet "$overlay/post.sha256"
sha256sum -c --strict --quiet %{SOURCE100}
patch -p1 --batch --fuzz=0 --forward --dry-run -i %{SOURCE99}
patch -p1 --batch --fuzz=0 --forward -i %{SOURCE99}
sha256sum -c --strict --quiet %{SOURCE101}
)
current="$overlay/boot-image-view"
mkdir "$current"
# Carry forward all unchanged seals into the real ARM64 source test.
awk 'NR==FNR {changed[$2]=$1; next}
     !($2 in changed) {print}' %{SOURCE101} "$overlay/post.sha256" > "$current/post.sha256"
cat %{SOURCE101} >> "$current/post.sha256"
if ! bash "$boot/tests/super-boot-update.sh" "$boot" "$current" > "$overlay/native-results.txt" 2>&1;then tail -n 100 "$overlay/native-results.txt";exit 1;fi
cat "$overlay/native-results.txt"
test "$(grep -c '^PASS: actual super boot updater' "$overlay/native-results.txt")" = 4
)
# UKE_SUPER_BOOT24_BUILD_END
(
boot=%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102
cd "$boot"
sha256sum -c --strict --quiet %{SOURCE104}
patch -p1 --batch --fuzz=0 --forward --dry-run -i %{SOURCE103}
patch -p1 --batch --fuzz=0 --forward -i %{SOURCE103}
sha256sum -c --strict --quiet %{SOURCE105}
printf '%%s  %%s\n' 35cf9b65b599c5680654d3569314dedd91dfa2dbe26b6fae1230a1e846bd647f %{SOURCE112} | sha256sum -c --strict --quiet -
bash %{SOURCE112} "$boot" "%{_builddir}/uke-control-2.8.1/o82-build"
git apply --check --whitespace=error %{SOURCE110}
git apply --whitespace=error %{SOURCE110}
git apply --reverse --check %{SOURCE110}
iris_prepare=$(mktemp -d)
sha256sum --strict -c <<'IRIS_SOURCE'
090bc8a7b1ac2dca436c128394f585446f276882a3d6af1dc1ca21f11c932b9d  %{SOURCE128}
IRIS_SOURCE
tar -xJf %{SOURCE128} -C "$iris_prepare"
(cd "$iris_prepare"; sha256sum -c --strict SHA256SUMS)
git apply --check --whitespace=error "$iris_prepare/prepare-iris-before-activation.patch"
git apply --whitespace=error "$iris_prepare/prepare-iris-before-activation.patch"
bash "$iris_prepare/check-prepare.sh" "$PWD/src/kernel-update.cpp"
git apply --reverse --check "$iris_prepare/prepare-iris-before-activation.patch"
notice=%{_builddir}/uke-control-boot-notify
sha256sum --strict -c "$notice/packaging/boot-before.sha256"
git apply --check --whitespace=error "$notice/packaging/boot-update.patch"
git apply --whitespace=error "$notice/packaging/boot-update.patch"
git apply --reverse --check "$notice/packaging/boot-update.patch"
install -m644 "$notice/shared/boot-notice.hpp" "$notice/packaging/boot-notice-publisher.hpp" src/
sha256sum --strict -c "$notice/packaging/boot-after.sha256"
sha256sum -c --strict <<'UKE_RUNNING_SLOT_SOURCES'
6897564cad82f2473106743ee4ac5cac8fda36de4883565d44f308c7747f8ede  %{SOURCE133}
91573f0c29fa43f2ac8d5deac395a370167fd7286c92fdf094e3a9ba8f22be8f  %{SOURCE134}
UKE_RUNNING_SLOT_SOURCES
git apply --check --whitespace=error %{SOURCE133}
git apply --whitespace=error %{SOURCE133}
git apply --reverse --check %{SOURCE133}
bash %{SOURCE134} src/kernel-update.cpp
)

# UKE_SETUP_CDC23_BUILD_BEGIN
(
control=%{_builddir}/uke-control-super-swap/legacy
overlay=%{_builddir}/uke-control-setup-cdc
(cd "$control";sha256sum -c --strict --quiet "$overlay/qualified-new-source.sha256")
if ! bash "$control/tests/setup-cdc.sh" "$control" > "$overlay/prepared-native-results.txt" 2>&1;then tail -n 80 "$overlay/prepared-native-results.txt";exit 1;fi
cat "$overlay/prepared-native-results.txt"
test "$(grep -c '^PASS: actual setup policy' "$overlay/prepared-native-results.txt")" = 4
)
# UKE_SETUP_CDC23_BUILD_END
(
%set_build_flags
cd %{_builddir}/uke-control-motion/uke-control
make -f packaging/motion.mk CXXFLAGS="$CXXFLAGS -std=c++20 -Wall -Wextra -Werror" LDFLAGS="$LDFLAGS" all
)
(
%set_build_flags
pogo_overlay=%{_builddir}/uke-control-pogo-integration
cd "$pogo_overlay/auth"
qcomtee=%{_builddir}/uke-qcomtee-fedora-sdk
export PKG_CONFIG_PATH="$qcomtee/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
bash %{_builddir}/ukectl/build-pogo-auth-mink.sh upstream/minkipc
)

(
cd %{_builddir}/uke-control-ssc-overlay/legacy
%set_build_flags
gcc $CFLAGS $LDFLAGS -std=gnu11 -Wall -Wextra -Werror -Wno-unused-parameter \
 -I include libhexagonrpc/*.c libhexagonrpc/interface/*.c hexagonrpcd/*.c \
 hexagonrpcd/interface/*.c -lsystemd -o uke-hexagonrpcd
g++ $CXXFLAGS $LDFLAGS -std=c++20 -Wall -Wextra -Werror ../inputs/ssc-cache.cpp -o uke-ssc-cache
)
(
cd %{_builddir}/uke-control-ssc-overlay/qualified
%set_build_flags
g++ $CXXFLAGS $LDFLAGS -std=c++20 -Wall -Wextra -Werror \
 -I%{_builddir}/uke-fastrpc-fedora-reference/root%{_includedir} -Wl,--export-dynamic fastrpc-notify-test.cpp -ldl -o fixture

g++ $CXXFLAGS $LDFLAGS -std=c++20 -Wall -Wextra -Werror \
 -Ifiles/upstream -I%{_builddir}/uke-fastrpc-fedora-reference/root%{_includedir}/fastrpc files/fastrpc-files.cpp -ldl -o files-fixture

g++ $CXXFLAGS $LDFLAGS -std=c++20 -Wall -Wextra -Werror -fPIC -shared \
 -I%{_builddir}/uke-fastrpc-fedora-reference/root%{_includedir} session/fastrpc-session-mocks.cpp -o session-mocks.so
g++ $CXXFLAGS $LDFLAGS -std=c++20 -Wall -Wextra -Werror \
 session/fastrpc-session-test.cpp -o session-fixture
g++ $CXXFLAGS $LDFLAGS -std=c++20 -Wall -Wextra -Werror \
 -Isession/reference session/fastrpc-session-abi.cpp -o session-abi

)
(
cd %{_builddir}/uke-control-adaptive/runtime
%set_build_flags
cmake -S src/adreno-stats -B redhat-linux-build -G Ninja \
 -DCMAKE_C_FLAGS_RELEASE:STRING=-DNDEBUG -DCMAKE_CXX_FLAGS_RELEASE:STRING=-DNDEBUG \
 -DCMAKE_Fortran_FLAGS_RELEASE:STRING=-DNDEBUG -DCMAKE_VERBOSE_MAKEFILE:BOOL=ON \
 -DCMAKE_INSTALL_DO_STRIP:BOOL=OFF -DCMAKE_INSTALL_PREFIX:PATH=/usr \
 -DCMAKE_INSTALL_FULL_SBINDIR:PATH=/usr/bin -DCMAKE_INSTALL_SBINDIR:PATH=bin \
 -DINCLUDE_INSTALL_DIR:PATH=/usr/include -DLIB_INSTALL_DIR:PATH=/usr/lib64 \
 -DSYSCONF_INSTALL_DIR:PATH=/etc -DSHARE_INSTALL_PREFIX:PATH=/usr/share \
 -DLIB_SUFFIX=64 -DBUILD_SHARED_LIBS:BOOL=ON
cmake --build redhat-linux-build -j"$RPM_BUILD_NCPUS" --verbose
adreno=%{_builddir}/uke-control-adaptive/adreno-rust
cmake -S "$adreno" -B "$adreno/build" -G Ninja -DCMAKE_INSTALL_PREFIX:PATH=/usr -DCMAKE_INSTALL_DO_STRIP:BOOL=OFF -DLIB_INSTALL_DIR:PATH=/usr/lib64 -DUKE_ADRENO_STATS_SOURCE="$adreno/adreno_stats.rs" -DBUILD_TESTING=ON "-DCMAKE_MODULE_LINKER_FLAGS=${LDFLAGS} -Wl,--wrap=posix_spawn_file_actions_addchdir $UKE_SPAWN_COMPAT_OBJECT"
cmake --build "$adreno/build" -j"$RPM_BUILD_NCPUS" --verbose
bash "%{SOURCE152}" "$adreno/build/libuke_adreno.so" > "$adreno/generated-plugin.requires"
)
boot_charge=%{_builddir}/uke-control-boot-charge58
printf '%%s  %%s\n' 355e11cb2de0be4af16711236c1ab3c4c9a9b063014c415a1a7fcf9db6ad6f76 %{SOURCE118} | sha256sum -c --strict --quiet -
mkdir "$boot_charge"
tar -xJf %{SOURCE118} -C "$boot_charge"
(cd "$boot_charge"; sha256sum -c --strict --quiet SHA256SUMS)
(
cd %{_builddir}/uke-control-charge/runtime
sha256sum -c --strict --quiet "$boot_charge/charge-before.sha256"
git apply --check --whitespace=error "$boot_charge/charge-after-wait.patch"
git apply --whitespace=error "$boot_charge/charge-after-wait.patch"
sha256sum -c --strict --quiet "$boot_charge/charge-after.sha256"
%{__cxx} %{build_cxxflags} -std=c++17 -UNDEBUG -Wall -Wextra -Werror tests/charge-control.cpp src/battery/control.cpp %{build_ldflags} -o "$boot_charge/test-charge-control"
"$boot_charge/test-charge-control"
)
bash "$boot_charge/vrr/tests/vrr-load.sh"
bash %{_builddir}/uke-control-speaker-overlay/tests/speaker-ensure-loaded.sh %{_builddir}/uke-control-speaker
bash %{_builddir}/uke-control-speaker-overlay/tests/speaker-provider.sh %{_builddir}/uke-control-speaker/src/audio/speaker-gain-preflight.sh
bash %{_builddir}/uke-control-brightness/tests/brightness-curve.sh
bash %{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/tests/critical-health.sh
bash %{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/tests/boot-health-report.sh
(
cd "%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1"
(
cd "%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1"

  CFLAGS="${CFLAGS:--O2 -flto=auto -ffat-lto-objects -fexceptions -g -grecord-gcc-switches -pipe -Wall -Werror=format-security -Wp,-U_FORTIFY_SOURCE,-D_FORTIFY_SOURCE=3 -Wp,-D_GLIBCXX_ASSERTIONS -specs=/usr/lib/rpm/redhat/redhat-hardened-cc1 -fstack-protector-strong -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -mbranch-protection=standard -fasynchronous-unwind-tables -fstack-clash-protection -fno-omit-frame-pointer -mno-omit-leaf-frame-pointer  }" ; export CFLAGS ; 
  CXXFLAGS="${CXXFLAGS:--O2 -flto=auto -ffat-lto-objects -fexceptions -g -grecord-gcc-switches -pipe -Wall -Werror=format-security -Wp,-U_FORTIFY_SOURCE,-D_FORTIFY_SOURCE=3 -Wp,-D_GLIBCXX_ASSERTIONS -specs=/usr/lib/rpm/redhat/redhat-hardened-cc1 -fstack-protector-strong -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -mbranch-protection=standard -fasynchronous-unwind-tables -fstack-clash-protection -fno-omit-frame-pointer -mno-omit-leaf-frame-pointer  }" ; export CXXFLAGS ; 
  FFLAGS="${FFLAGS:--O2 -flto=auto -ffat-lto-objects -fexceptions -g -grecord-gcc-switches -pipe -Wall -Wp,-U_FORTIFY_SOURCE,-D_FORTIFY_SOURCE=3 -Wp,-D_GLIBCXX_ASSERTIONS -specs=/usr/lib/rpm/redhat/redhat-hardened-cc1 -fstack-protector-strong -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -mbranch-protection=standard -fasynchronous-unwind-tables -fstack-clash-protection -fno-omit-frame-pointer -mno-omit-leaf-frame-pointer -I/usr/lib64/gfortran/modules  }" ; export FFLAGS ; 
  FCFLAGS="${FCFLAGS:--O2 -flto=auto -ffat-lto-objects -fexceptions -g -grecord-gcc-switches -pipe -Wall -Wp,-U_FORTIFY_SOURCE,-D_FORTIFY_SOURCE=3 -Wp,-D_GLIBCXX_ASSERTIONS -specs=/usr/lib/rpm/redhat/redhat-hardened-cc1 -fstack-protector-strong -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -mbranch-protection=standard -fasynchronous-unwind-tables -fstack-clash-protection -fno-omit-frame-pointer -mno-omit-leaf-frame-pointer -I/usr/lib64/gfortran/modules  }" ; export FCFLAGS ; 
  VALAFLAGS="${VALAFLAGS:--g}" ; export VALAFLAGS ;
  RUSTFLAGS="${RUSTFLAGS:--Copt-level=3 -Cdebuginfo=2 -Ccodegen-units=1 -Cstrip=none -Cforce-frame-pointers=yes -Clink-arg=-specs=/usr/lib/rpm/redhat/redhat-package-notes --cap-lints=warn}" ; export RUSTFLAGS ; 
  LDFLAGS="${LDFLAGS:--Wl,-z,relro -Wl,--as-needed  -Wl,-z,pack-relative-relocs -Wl,-z,now -specs=/usr/lib/rpm/redhat/redhat-hardened-ld -specs=/usr/lib/rpm/redhat/redhat-hardened-ld-errors -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -Wl,--build-id=sha1 -specs=/usr/lib/rpm/redhat/redhat-package-notes  }" ; export LDFLAGS ; 
  LT_SYS_LIBRARY_PATH="${LT_SYS_LIBRARY_PATH:-/usr/lib64:}" ; export LT_SYS_LIBRARY_PATH ; 
  CC="${CC:-gcc}" ; export CC ; 
  CXX="${CXX:-g++}" ; export CXX
/usr/bin/make -O -j${RPM_BUILD_NCPUS} V=1 VERBOSE=1
# Build the Rust commands, terminal and startup helper, then run the capacity fixture.
(
"$CC" $CFLAGS -std=c11 -UNDEBUG -Wall -Wextra -Werror -I "$PWD/shared" %{_builddir}/ukectl/tests/led-broker-abi.c $LDFLAGS -lsystemd -o %{_builddir}/ukectl/led-broker-abi
%{_builddir}/ukectl/led-broker-abi
cd %{_builddir}/ukectl
cargo build --offline --release --target-dir target
pogo_auth=%{_builddir}/uke-control-pogo-integration/auth/build
qcomtee=%{_builddir}/uke-qcomtee-fedora-sdk
UKE_POGO_MINK_DIR="$pogo_auth/mink" UKE_POGO_QCOMTEE_LIBDIR="$qcomtee%{_libdir}" \
    cargo build --offline --release --target-dir target --features pogo-auth-runtime --bin uke-pogo-auth
install -m755 target/release/uke-pogo-auth "$pogo_auth/uke-pogo-auth"
readelf -d "$pogo_auth/uke-pogo-auth" > pogo-auth-rust-linkage.txt
grep -F 'Shared library: [libqcomtee.so.1]' pogo-auth-rust-linkage.txt
! grep -Eq '\((RPATH|RUNPATH)\)|libstdc\+\+' pogo-auth-rust-linkage.txt
cargo build --offline --release --target-dir target/speaker-runtime --manifest-path tools/speaker-runtime/Cargo.toml
cargo build --offline --release --target-dir target/fastrpc-integration --manifest-path tools/fastrpc-integration/Cargo.toml
ssc=%{_builddir}/uke-control-ssc-overlay/qualified
install -m755 target/fastrpc-integration/release/uke-fastrpc-session "$ssc/session-worker"
install -m755 target/fastrpc-integration/release/libuke_fastrpc_notify.so "$ssc/libuke-fastrpc-notify.so"
install -m755 target/release/uke-ssc-cache %{_builddir}/uke-control-fastrpc-provider/uke-ssc-cache
)
install -m755 %{_builddir}/ukectl/target/release/ukectl build/ukectl
CXX="$CXX" bash tests/root-capacity.sh


)


)

contract=%{_builddir}/uke-control-frontend-contract
mapfile -t client_libraries < <(find %{_builddir}/uke-control-2.8.1/work -type f -path '*/build/libuke-control-client.so.1')
test ${#client_libraries[@]} = 1
library=${client_libraries[0]}
cmp "$contract/client.hpp" "${library%/build/libuke-control-client.so.1}/src/client.hpp"
g++ %{build_cxxflags} -std=c++20 -Wall -Wextra -I"$contract" "$contract/frontend-request.cpp" "$library" -o "$contract/frontend-request"
printf '%s\n' "${library%/*}" > "$contract/library-directory"

(
cd "%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102"
ulimit -c 0
g++ -std=c++20 -O2 -UNDEBUG -Wall -Wextra -Werror -I src "-DUKE_TOUCH_HEALTH_SOURCE=\"$PWD/tests/fixtures/touch-health-before-stats.hpp\"" tests/touch-health.cpp -o touch-health-before
set +e
./touch-health-before > touch-health-before.log 2>&1
touch_health_status=$?
set -e
if test "$touch_health_status" != 134; then cat touch-health-before.log; exit 1; fi
grep -Fq 'Additive touch statistics must retain readiness admission' touch-health-before.log
echo 'Original touch-health consumer rejects additive statistics (expected status134)'
g++ -O2 -flto=auto -ffat-lto-objects -fexceptions -g -grecord-gcc-switches -pipe -Wall -Wno-complain-wrong-lang -Werror=format-security -Wp,-U_FORTIFY_SOURCE,-D_FORTIFY_SOURCE=3 -Wp,-D_GLIBCXX_ASSERTIONS -specs=/usr/lib/rpm/redhat/redhat-hardened-cc1 -fstack-protector-strong -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -mbranch-protection=standard -fasynchronous-unwind-tables -fstack-clash-protection -fno-omit-frame-pointer -mno-omit-leaf-frame-pointer -std=c++17 -ffile-prefix-map=$PWD=. src/esp32-cdc.cpp -o uke-esp32-cdc -Wl,-z,relro -Wl,--as-needed  -Wl,-z,pack-relative-relocs -Wl,-z,now -specs=/usr/lib/rpm/redhat/redhat-hardened-ld -specs=/usr/lib/rpm/redhat/redhat-hardened-ld-errors -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -Wl,--build-id=sha1 -specs=/usr/lib/rpm/redhat/redhat-package-notes  
g++ -O2 -flto=auto -ffat-lto-objects -fexceptions -g -grecord-gcc-switches -pipe -Wall -Wno-complain-wrong-lang -Werror=format-security -Wp,-U_FORTIFY_SOURCE,-D_FORTIFY_SOURCE=3 -Wp,-D_GLIBCXX_ASSERTIONS -specs=/usr/lib/rpm/redhat/redhat-hardened-cc1 -fstack-protector-strong -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -mbranch-protection=standard -fasynchronous-unwind-tables -fstack-clash-protection -fno-omit-frame-pointer -mno-omit-leaf-frame-pointer -std=c++17 -Wall -Wextra -Werror -ffile-prefix-map=$PWD=. src/boot-guard.cpp -o uke-boot-guard $(pkg-config --cflags --libs libsystemd wayland-client) -Wl,-z,relro -Wl,--as-needed  -Wl,-z,pack-relative-relocs -Wl,-z,now -specs=/usr/lib/rpm/redhat/redhat-hardened-ld -specs=/usr/lib/rpm/redhat/redhat-hardened-ld-errors -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -Wl,--build-id=sha1 -specs=/usr/lib/rpm/redhat/redhat-package-notes  
g++ -O2 -flto=auto -ffat-lto-objects -fexceptions -g -grecord-gcc-switches -pipe -Wall -Wno-complain-wrong-lang -Werror=format-security -Wp,-U_FORTIFY_SOURCE,-D_FORTIFY_SOURCE=3 -Wp,-D_GLIBCXX_ASSERTIONS -specs=/usr/lib/rpm/redhat/redhat-hardened-cc1 -fstack-protector-strong -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -mbranch-protection=standard -fasynchronous-unwind-tables -fstack-clash-protection -fno-omit-frame-pointer -mno-omit-leaf-frame-pointer -std=c++17 -Wall -Wextra -Werror -ffile-prefix-map=$PWD=. src/reboot.cpp -o uke-reboot $(pkg-config --cflags --libs libsystemd) -Wl,-z,relro -Wl,--as-needed  -Wl,-z,pack-relative-relocs -Wl,-z,now -specs=/usr/lib/rpm/redhat/redhat-hardened-ld -specs=/usr/lib/rpm/redhat/redhat-hardened-ld-errors -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -Wl,--build-id=sha1 -specs=/usr/lib/rpm/redhat/redhat-package-notes  
(cd %{_builddir}/uke-touch-thp; cargo build --offline --release --bin uke-touch-thp)

)


(
mkdir -p '%{_builddir}/uke-control-2.8.1/o82-build/'
cd '%{_builddir}/uke-control-2.8.1/o82-build/'
g++ -std=c++20 %{optflags} -UNDEBUG -Wall -Wextra -Werror \
    o82-color-profile.cpp $(pkg-config --cflags --libs json-c lcms2 openssl) \
    %{build_ldflags} -o uke-o82-color-profile

)


%{__cxx} %{build_cxxflags} -std=c++20 -Wall -Wextra -Werror $(pkg-config --cflags jsoncpp libsystemd) %{_builddir}/uke-control-brightness/src/brightness-curve.cpp %{build_ldflags} $(pkg-config --libs jsoncpp libsystemd) -o %{_builddir}/uke-control-brightness/brightness-curve
%install
face=%{_builddir}/uke-face-unlock
install -Dpm755 "$face/face-unlock" %{buildroot}%{_libexecdir}/uke-control/face-unlock
install -Dpm755 "$face/pam_uke_face_unlock.so" %{buildroot}%{_pam_moduledir}/pam_uke_face_unlock.so
install -Dpm644 "$face/packaging/kde-face" %{buildroot}%{_prefix}/lib/pam.d/kde-face
install -Dpm644 "$face/packaging/uke-face-unlock.socket" %{buildroot}%{_unitdir}/uke-face-unlock.socket
install -Dpm644 "$face/packaging/uke-face-unlock@.service" %{buildroot}%{_unitdir}/uke-face-unlock@.service
install -Dpm644 "$face/packaging/80-uke-face-unlock.preset" %{buildroot}%{_unitdir}-preset/80-uke-face-unlock.preset
install -Dpm644 "$face/packaging/uke-face-unlock.conf" %{buildroot}%{_tmpfilesdir}/uke-face-unlock.conf
install -Dpm644 "$face/packaging/org.senemos.uke.face-unlock.policy" %{buildroot}%{_datadir}/polkit-1/actions/org.senemos.uke.face-unlock.policy
install -dm0700 %{buildroot}%{_sharedstatedir}/uke-face-unlock
install -d %{buildroot}%{_datadir}/uke-control/face-unlock %{buildroot}%{_licensedir}/uke-control/face-unlock
install -pm644 "$face"/models/*.onnx %{buildroot}%{_datadir}/uke-control/face-unlock/
install -pm644 "$face"/packaging/*-LICENSE %{buildroot}%{_licensedir}/uke-control/face-unlock/
install -Dpm644 "$face/README.md" %{buildroot}%{_docdir}/uke-control/FACE-UNLOCK.md
mi_fc2=%{_builddir}/uke-mi-fc2
for tool in uke-mi-fc2-launch uke-mi-fc2-fuse; do
    install -Dpm755 "$mi_fc2/$tool" "%{buildroot}%{_libexecdir}/uke-control/$tool"
done
install -Dpm644 "$mi_fc2/uke-mi-fc2.service" %{buildroot}%{_unitdir}/uke-mi-fc2.service
install -Dpm644 "$mi_fc2/76-uke-mi-fc2.rules" %{buildroot}%{_udevrulesdir}/76-uke-mi-fc2.rules
cache=%{_builddir}/uke-shader-cache-1.8.0
install -Dpm755 "$cache/src/uke-shader-cache" %{buildroot}%{_bindir}/uke-shader-cache
install -Dpm644 "$cache/LICENSE" %{buildroot}%{_licensedir}/uke-shader-cache/LICENSE
install -Dpm644 "$cache/docs/SHADER-CACHE.md" %{buildroot}%{_docdir}/uke-shader-cache/SHADER-CACHE.md
(
source=%{_builddir}/media-runtime
while IFS= read -r path; do test ! -e "%{buildroot}$path" && test ! -L "%{buildroot}$path" || exit 1; done < "$source/payload-paths"
mkdir -p %{buildroot}
cp -a "$source/payload/." %{buildroot}/
install -Dpm755 "$source/color/o82-factory-profile" %{buildroot}%{_libexecdir}/uke-control/o82-factory-profile
)
install -Dpm755 %{SOURCE160} %{buildroot}%{_bindir}/uke-kwin-fallback
install -Dpm755 %{SOURCE162} %{buildroot}%{_bindir}/uke-fex-vulkan
install -Dpm644 %{SOURCE163} %{buildroot}%{_datadir}/uke-control/compat/fex-native-vulkan.json
install -Dpm644 %{SOURCE164} %{buildroot}%{_docdir}/uke-control/fex-vulkan.md
install -Dpm644 %{SOURCE165} %{buildroot}%{_datadir}/wireplumber/scripts/uke-playback-fallback.lua
install -Dpm644 %{SOURCE166} %{buildroot}%{_datadir}/wireplumber/wireplumber.conf.d/97-uke-playback-fallback.conf
install -Dpm644 %{SOURCE168} %{buildroot}%{_docdir}/uke-control/audio-fallback.md
install -Dpm755 %{SOURCE175} %{buildroot}%{_bindir}/uke-zram-recompress
install -Dpm644 %{SOURCE177} %{buildroot}%{_docdir}/uke-control/zram-recompression.md
install -Dpm755 %{SOURCE178} %{buildroot}%{_bindir}/uke-damon-cold
install -Dpm644 %{SOURCE180} %{buildroot}%{_docdir}/uke-control/damon-cold.md
install -Dpm755 %{_builddir}/uke-psi-background %{buildroot}%{_bindir}/uke-psi-background
install -Dpm644 %{SOURCE183} %{buildroot}%{_docdir}/uke-control/psi-background.md
install -Dpm755 %{SOURCE184} %{buildroot}%{_bindir}/uke-local-ai
install -Dpm644 %{SOURCE185} %{buildroot}%{_docdir}/uke-control/local-ai.md
install -Dpm644 %{SOURCE186} %{buildroot}%{_docdir}/uke-control/ethernet-autosuspend.md
install -Dpm755 %{SOURCE190} %{buildroot}%{_bindir}/uke-userspace-rollback
install -Dpm644 %{SOURCE191} %{buildroot}%{_docdir}/uke-control/userspace-rollback.md
install -Dpm755 %{SOURCE194} %{buildroot}%{_bindir}/uke-krdp-share
install -Dpm644 %{SOURCE195} %{buildroot}%{_docdir}/uke-control/krdp-share.md
install -Dm755 %{_builddir}/ukectl/target/release/offline-target-generator %{buildroot}%{_prefix}/lib/systemd/system-generators/uke-offline-target-generator
cmp %{_builddir}/ukectl/target/release/offline-target-generator %{buildroot}%{_prefix}/lib/systemd/system-generators/uke-offline-target-generator
o82_effect=%{buildroot}%{_datadir}/kwin/effects/uke-o82-resolution-continuity
install -Dm644 %{SOURCE135} "$o82_effect/metadata.json"
install -Dm644 %{SOURCE136} "$o82_effect/contents/code/main.js"
cmp %{SOURCE135} "$o82_effect/metadata.json"
cmp %{SOURCE136} "$o82_effect/contents/code/main.js"
(
dock=%{_builddir}/uke-control-display-dock
install -Dm755 %{_builddir}/ukectl/target/release/uke-display-dock %{buildroot}%{_libexecdir}/uke-control/display-dock
cmp %{_builddir}/ukectl/target/release/uke-display-dock %{buildroot}%{_libexecdir}/uke-control/display-dock
install -Dm644 "$dock/packaging/uke-control-display-dock.service" %{buildroot}%{_userunitdir}/uke-control-display-dock.service
install -d %{buildroot}%{_userunitdir}/graphical-session.target.wants
ln -s ../uke-control-display-dock.service %{buildroot}%{_userunitdir}/graphical-session.target.wants/uke-control-display-dock.service
)
(
notice=%{_builddir}/uke-control-boot-notify
install -Dm755 %{_builddir}/ukectl/target/release/boot-notify %{buildroot}%{_libexecdir}/uke-control/boot-notify
cmp %{_builddir}/ukectl/target/release/boot-notify %{buildroot}%{_libexecdir}/uke-control/boot-notify
install -Dm644 "$notice/packaging/uke-boot-notify.service" %{buildroot}%{_userunitdir}/uke-boot-notify.service
install -Dm644 "$notice/packaging/uke-boot-notify.path" %{buildroot}%{_userunitdir}/uke-boot-notify.path
install -d %{buildroot}%{_userunitdir}/graphical-session.target.wants
ln -s ../uke-boot-notify.service %{buildroot}%{_userunitdir}/graphical-session.target.wants/uke-boot-notify.service
ln -s ../uke-boot-notify.path %{buildroot}%{_userunitdir}/graphical-session.target.wants/uke-boot-notify.path
install -Dm644 "$notice/packaging/50-uke-boot-notify.conf" %{buildroot}%{_unitdir}/uke-userdata-fallback.service.d/50-uke-boot-notify.conf
install -Dm644 "$notice/packaging/org.senemos.uke.kernel-notification.policy" %{buildroot}%{_datadir}/polkit-1/actions/org.senemos.uke.kernel-notification.policy
install -dm755 %{buildroot}%{_sharedstatedir}/senemos/kernel-notifications
)
motion=%{_builddir}/uke-control-motion/uke-control
install -Dm755 %{_builddir}/ukectl/target/release/uke-motion %{buildroot}/usr/libexec/uke-control/motion
cmp %{_builddir}/ukectl/target/release/uke-motion %{buildroot}/usr/libexec/uke-control/motion
install -Dm755 %{_builddir}/ukectl/target/release/uke-motion-policy %{buildroot}/usr/libexec/uke-control/motion-policy
ln %{buildroot}/usr/libexec/uke-control/motion-policy %{buildroot}/usr/libexec/uke-control/motion-policy-erase-%{version}
install -Dm644 "$motion/build/motion/selinux/uke_control_motion.cil" %{buildroot}/usr/share/selinux/packages/uke_control_motion.cil
install -Dm644 "$motion/packaging/uke-control-motion.service" %{buildroot}/usr/lib/systemd/system/uke-control-motion.service
install -Dm644 "$motion/packaging/org.senemos.Uke.Motion1.service" %{buildroot}/usr/share/dbus-1/system-services/org.senemos.Uke.Motion1.service
install -Dm644 "$motion/packaging/org.senemos.Uke.Motion1.conf" %{buildroot}/usr/share/dbus-1/system.d/org.senemos.Uke.Motion1.conf
install -Dm644 "$motion/packaging/org.senemos.uke.motion.policy" %{buildroot}/usr/share/polkit-1/actions/org.senemos.uke.motion.policy
install -Dm644 "$motion/docs/MOTION1.md" %{buildroot}%{_docdir}/uke-control/MOTION1.md
pogo_overlay=%{_builddir}/uke-control-pogo-integration
install -Dm755 "$pogo_overlay/auth/build/uke-pogo-auth" %{buildroot}/usr/libexec/uke-pogo-auth
install -Dm755 %{_builddir}/ukectl/target/release/uke-pogo-desktop %{buildroot}/usr/libexec/uke-pogo-desktop
cmp %{_builddir}/ukectl/target/release/uke-pogo-desktop %{buildroot}/usr/libexec/uke-pogo-desktop
install -Dm644 "$pogo_overlay/auth/uke-pogo-auth/packaging/uke-pogo-auth.service" %{buildroot}/usr/lib/systemd/system/uke-pogo-auth.service
install -Dm644 "$pogo_overlay/desktop/packaging/pogo-attachment.conf" %{buildroot}/usr/lib/systemd/system/uke-pogo-auth.service.d/pogo-attachment.conf
install -Dm644 "$pogo_overlay/desktop/packaging/uke-pogo-desktop.service" %{buildroot}/usr/lib/systemd/user/uke-pogo-desktop.service
install -Dm644 "$pogo_overlay/desktop/packaging/70-uke-pogo.rules" %{buildroot}/usr/lib/udev/rules.d/70-uke-pogo.rules
install -Dm644 "$pogo_overlay/desktop/packaging/uke-pogo-desktop.desktop" %{buildroot}/etc/xdg/autostart/uke-pogo-desktop.desktop
install -Dm644 "$pogo_overlay/auth/uke-pogo-auth/LICENSE" %{buildroot}%{_licensedir}/%{name}/pogo/MIT-LICENSE.txt
for library in minkipc quic-teec;do
 install -Dm644 "$pogo_overlay/auth/upstream/$library/LICENSE.txt" "%{buildroot}%{_licensedir}/%{name}/pogo/$library-LICENSE.txt"
done
install -Dm644 "$pogo_overlay/auth/upstream/qcbor/LICENSE" %{buildroot}%{_licensedir}/%{name}/pogo/qcbor-LICENSE.txt
install -Dm644 "$pogo_overlay/auth/upstream/quic-teec/libqcomtee/src/linux/tee.h" %{buildroot}%{_licensedir}/%{name}/pogo/LINARO-tee-interface-notice.h
install -Dm644 "$pogo_overlay/desktop/LICENSE" %{buildroot}%{_licensedir}/%{name}/pogo/DESKTOP-LICENSE.txt
install -Dm644 "$pogo_overlay/auth/uke-pogo-auth/README.md" %{buildroot}%{_docdir}/%{name}/POGO-AUTH.md
install -Dm644 "$pogo_overlay/desktop/README.md" %{buildroot}%{_docdir}/%{name}/POGO-DESKTOP.md
install -Dm644 "$pogo_overlay/docs/POGO-INTEGRATION.md" %{buildroot}%{_docdir}/%{name}/POGO-INTEGRATION.md

fastrpc_overlay=%{_builddir}/uke-control-fastrpc-provider
for unit_file in "$fastrpc_overlay"/src/fastrpc/*;do
 install -Dm644 "$unit_file" "%{buildroot}/usr/lib/systemd/system/$(basename "$unit_file")"
done
bash "$fastrpc_overlay/packaging/stage-fastrpc-root.sh" %{buildroot}/usr/share/uke-control/fastrpc-root
install -Dm644 "$fastrpc_overlay/docs/FASTRPC-PROVIDER.md" %{buildroot}%{_docdir}/%{name}/FASTRPC-PROVIDER.md
ssc=%{_builddir}/uke-control-ssc-overlay
# UKE_FASTRPC_RETIRED_BLOCK_4
install -Dm755 "$fastrpc_overlay/uke-ssc-cache" %{buildroot}/usr/libexec/uke-ssc-cache
cmp %{_builddir}/ukectl/target/release/uke-ssc-cache %{buildroot}%{_libexecdir}/uke-ssc-cache
# UKE_FASTRPC_RETIRED_BLOCK_6
install -Dm644 "$ssc/inputs/iio-ssc-order.conf" %{buildroot}/usr/lib/systemd/system/iio-sensor-proxy.service.d/uke-ssc.conf
install -Dm644 "$ssc/inputs/70-uke-ssc.rules" %{buildroot}/usr/lib/udev/rules.d/70-uke-ssc.rules
install -Dm644 "$ssc/legacy/COPYING" %{buildroot}/usr/share/licenses/uke-ssc-fileservice/COPYING
install -Dm755 "$ssc/qualified/session-worker" %{buildroot}/usr/libexec/uke-control/fastrpc-session
install -Dm755 "$ssc/qualified/libuke-fastrpc-notify.so" %{buildroot}/usr/lib64/uke-control/libuke-fastrpc-notify.so
cmp "$ssc/qualified/session-worker" %{buildroot}/usr/libexec/uke-control/fastrpc-session
cmp "$ssc/qualified/libuke-fastrpc-notify.so" %{buildroot}/usr/lib64/uke-control/libuke-fastrpc-notify.so
adaptive=%{_builddir}/uke-control-adaptive/runtime
DESTDIR=%{buildroot} cmake --install %{_builddir}/uke-control-adaptive/adreno-rust/build
for item in adreno.page;do install -Dm644 "$adaptive/packaging/$item" %{buildroot}/usr/share/plasma-systemmonitor/$item;done
install -Dm644 "$adaptive/packaging/uke-adaptive-display.target" %{buildroot}/usr/lib/systemd/system/uke-adaptive-display.target
install -Dm644 "$adaptive/packaging/80-uke-adaptive-display.preset" %{buildroot}/usr/lib/systemd/system-preset/80-uke-adaptive-display.preset
for item in 71-uke-tablet-mode.rules 61-uke-display-ddc.rules;do install -Dm644 "$adaptive/packaging/$item" %{buildroot}/usr/lib/udev/rules.d/$item;done
install -Dm644 "$adaptive/packaging/60-block-scheduler.rules" %{buildroot}/etc/udev/rules.d/60-block-scheduler.rules
for item in powerdevilrc kwinoutputconfig.json;do install -Dm644 "$adaptive/packaging/$item" %{buildroot}/etc/xdg/$item;done
install -Dm755 %{_builddir}/ukectl/target/release/uke-ddc-config %{buildroot}/usr/libexec/senemos-uke/uke-ddc-config
cmp %{_builddir}/ukectl/target/release/uke-ddc-config %{buildroot}/usr/libexec/senemos-uke/uke-ddc-config
install -Dm644 "$adaptive/packaging/60-uke-display-ddc.conf" %{buildroot}/usr/lib/systemd/user/plasma-powerdevil.service.d/60-uke-display-ddc.conf
install -Dm644 "$adaptive/packaging/30-uke-s2idle.conf" %{buildroot}/usr/lib/systemd/sleep.conf.d/30-uke-s2idle.conf
install -Dm644 "$adaptive/packaging/uke-suspend.conf" %{buildroot}/usr/lib/tmpfiles.d/uke-suspend.conf
for item in ADAPTIVE-DISPLAY.md DISPLAY-CONTROLS.md SUSPEND.md SERVICE-POLICY.md GPU-MONITORING.md;do
 install -Dm644 "$adaptive/docs/$item" %{buildroot}/usr/share/doc/uke-adaptive-display/$item
done
install -Dm644 "$adaptive/LICENSE" %{buildroot}/usr/share/licenses/uke-adaptive-display/LICENSE
battery_runtime=%{_builddir}/uke-control-battery/runtime
install -Dm755 %{_builddir}/ukectl/target/release/uke-battery %{buildroot}%{_bindir}/uke-battery
cmp %{_builddir}/ukectl/target/release/uke-battery %{buildroot}%{_bindir}/uke-battery
install -Dm755 %{_builddir}/ukectl/target/release/uke-offline-charge %{buildroot}%{_libexecdir}/uke-offline-charge
cmp %{_builddir}/ukectl/target/release/uke-offline-charge %{buildroot}%{_libexecdir}/uke-offline-charge
for unit in uke-battery.service uke-offline-charge.service uke-offline-charge.target;do
 install -Dm644 "$battery_runtime/packaging/systemd/$unit" %{buildroot}%{_unitdir}/$unit
done
install -Dm644 "$battery_runtime/packaging/systemd/90-uke-battery.preset" %{buildroot}%{_presetdir}/90-uke-battery.preset
install -Dm644 %{SOURCE54} %{buildroot}%{_sysusersdir}/uke-battery.conf
for item in org.senemos.Uke.Battery1.conf org.senemos.Uke.Battery1.service;do
 case $item in *.conf) directory=system.d;; *.service) directory=system-services;; esac
 install -Dm644 "$battery_runtime/packaging/dbus/$item" %{buildroot}%{_datadir}/dbus-1/$directory/$item
done
for item in battery-profile.json model-profile.json;do install -Dm644 "$battery_runtime/manifests/$item" %{buildroot}%{_datadir}/uke-battery/$item;done
for item in README.md SOURCE-SHA256SUMS pack-variant-source.json;do install -Dm644 "$battery_runtime/$item" %{buildroot}%{_docdir}/uke-battery-observer/$item;done
for item in BATTERY.md RUNTIME-PROFILE.md BATTERY-ENGINEERING.md;do install -Dm644 "$battery_runtime/docs/$item" %{buildroot}%{_docdir}/uke-battery-observer/$item;done
install -Dm644 "$battery_runtime/docs/OFFLINE-CHARGING.md" %{buildroot}%{_docdir}/uke-offline-charge/OFFLINE-CHARGING.md
for package in uke-battery-observer uke-offline-charge;do install -Dm644 "$battery_runtime/LICENSE" %{buildroot}%{_licensedir}/$package/LICENSE;done
charge_runtime=%{_builddir}/uke-control-charge/runtime
install -Dm755 %{_builddir}/ukectl/target/release/uke-charge-control %{buildroot}%{_libexecdir}/uke-charge-control
cmp %{_builddir}/ukectl/target/release/uke-charge-control %{buildroot}%{_libexecdir}/uke-charge-control
install -Dm644 "$charge_runtime/manifests/protection-readiness.json" %{buildroot}%{_datadir}/uke-battery/protection-readiness.json
for unit in control automatic protection;do
 install -Dm644 "$charge_runtime/packaging/systemd/uke-charge-$unit.service" %{buildroot}%{_unitdir}/uke-charge-$unit.service
done
printf '%s  %s\n' d64665c8183d12617def9e085802344eeeacc9dcd76d9b8f10da9cfb9d2cb381 %{SOURCE106} | sha256sum -c --strict --quiet -
udevadm verify --no-summary %{SOURCE106}
install -Dm644 %{SOURCE106} %{buildroot}%{_udevrulesdir}/80-uke-charge-protection.rules
printf '%s  %s\n' 0d17a6b81e6556b334e7c91c39e4e338d1d3dd437de8a26355ac9cc98ccf6ff2 %{SOURCE107} | sha256sum -c --strict --quiet -
install -Dm644 %{SOURCE107} %{buildroot}%{_unitdir}/uke-charge-protection.service
cmp %{SOURCE107} %{buildroot}%{_unitdir}/uke-charge-protection.service
startup=%{_builddir}/uke-control-startup-fixes
install -d "$startup"
printf '%s  %s\n' 4eeab990852443147aac50b512d1437e1925d24df218a8b4349608fffd0bd373 %{SOURCE143} | sha256sum -c --strict --quiet -
tar -xJf %{SOURCE143} -C "$startup"
(cd "$startup" && sha256sum -c --strict --quiet SHA256SUMS)
udevadm verify --no-summary "$startup/80-uke-charge-protection.rules"
install -Dm644 "$startup/80-uke-charge-protection.rules" %{buildroot}%{_udevrulesdir}/80-uke-charge-protection.rules
install -Dm644 "$startup/uke-charge-protection.service" %{buildroot}%{_unitdir}/uke-charge-protection.service
install -Dm644 "$startup/uke-charge-protection-coldplug.service" %{buildroot}%{_unitdir}/uke-charge-protection-coldplug.service
install -Dm644 %{_builddir}/ukectl/packaging/uke-charge-night.service %{buildroot}%{_unitdir}/uke-charge-night.service
install -Dm755 %{_builddir}/ukectl/target/release/uke-control-audio-reprobe %{buildroot}%{_libexecdir}/uke-control-audio-reprobe
cmp %{_builddir}/ukectl/target/release/uke-control-audio-reprobe %{buildroot}%{_libexecdir}/uke-control-audio-reprobe
install -Dm644 "$startup/uke-control-audio-reprobe.service" %{buildroot}%{_userunitdir}/uke-control-audio-reprobe.service
install -Dm644 "$startup/uke-control-audio-reprobe.timer" %{buildroot}%{_userunitdir}/uke-control-audio-reprobe.timer
ln -s ../uke-control-audio-reprobe.timer %{buildroot}%{_userunitdir}/graphical-session.target.wants/uke-control-audio-reprobe.timer
install -Dm644 "$startup/uke-systemd-hostname-label.conf" %{buildroot}%{_tmpfilesdir}/uke-systemd-hostname-label.conf
install -Dm644 "$startup/60-uke-config-directory-mode.conf" %{buildroot}%{_unitdir}/bluetooth.service.d/60-uke-config-directory-mode.conf
install -Dm644 "$charge_runtime/packaging/systemd/91-uke-charge-control.preset" %{buildroot}%{_presetdir}/91-uke-charge-control.preset
printf '%s\n' 'disable uke-charge-night.service' >> %{buildroot}%{_presetdir}/91-uke-charge-control.preset
install -Dm644 "$charge_runtime/manifests/control-profile.json" %{buildroot}%{_sysconfdir}/uke-battery/control-profile.json
install -Dm644 "$charge_runtime/packaging/upower/60-uke-battery-safety.conf" %{buildroot}%{_sysconfdir}/UPower/UPower.conf.d/60-uke-battery-safety.conf
for doc in CHARGE-CONTROL.md CHARGING-PROTOCOLS.md BATTERY-LONGEVITY.md CHARGE-PUMP-PROTECTION.md OSS-CHARGING-INVENTORY.tsv CHARGING-DOCUMENTS.tsv;do
 install -Dm644 "$charge_runtime/docs/$doc" %{buildroot}%{_docdir}/uke-charge-control/$doc
done
install -Dm644 "$charge_runtime/LICENSE" %{buildroot}%{_licensedir}/uke-charge-control/LICENSE
install -Dm644 %{SOURCE42} %{buildroot}/usr/lib/udev/rules.d/89-uke-native-proximity.rules
install -Dm644 %{SOURCE43} %{buildroot}%{_docdir}/uke-control/NATIVE-PROXIMITY-SELECTION.md
install -Dm755 %{_builddir}/ukectl/target/release/uke-nfc-tag %{buildroot}/usr/bin/uke-nfc-tag
cmp %{_builddir}/ukectl/target/release/uke-nfc-tag %{buildroot}%{_bindir}/uke-nfc-tag
install -Dm644 %{_builddir}/uke-control-nfc/nfc/70-uke-nfc-ir.rules %{buildroot}/usr/lib/udev/rules.d/70-uke-nfc-ir.rules
install -Dm644 %{_builddir}/uke-control-nfc/nfc/README.md %{buildroot}%{_docdir}/uke-control/NFC-IR.md
install -Dm644 %{_builddir}/uke-control-nfc/nfc/uapi-source.json %{buildroot}%{_docdir}/uke-control/nfc-uapi-source.json
install -Dm644 %{_builddir}/uke-control-nfc/NFC-CONSOLIDATION.md %{buildroot}%{_docdir}/uke-control/NFC-CONSOLIDATION.md
install -Dm644 %{_builddir}/uke-control-nfc/NFC-SOURCE.json %{buildroot}%{_docdir}/uke-control/NFC-SOURCE.json
(
cd "%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1"
(
cd "%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1"
install -Dm755 %{_builddir}/ukectl/target/release/ukectl-cli %{buildroot}/usr/bin/uke-control
ln -s uke-control %{buildroot}/usr/bin/ukectl
install -Dm644 %{_builddir}/ukectl/packaging/uke-background.slice %{buildroot}%{_unitdir}/uke-background.slice
install -Dm644 %{_builddir}/ukectl/packaging/uke-background.slice %{buildroot}%{_userunitdir}/uke-background.slice
install -Dm644 %{_builddir}/ukectl/packaging/60-uke-background-io.conf %{buildroot}%{_unitdir}/user@.service.d/60-uke-background-io.conf

install -Dm644 packaging/50-uke-display-handoff.conf \
    %{buildroot}%{_unitdir}/plymouth-quit.service.d/50-uke-display-handoff.conf
install -Dm644 packaging/50-uke-display-handoff-wait.conf \
    %{buildroot}%{_unitdir}/plymouth-quit-wait.service.d/50-uke-display-handoff.conf
# UKE_SWAP_READY28_INSTALL_BEGIN
overlay=%{_builddir}/uke-control-swap-ready
install -Dm644 "$overlay/uke-swap-ready.service" %{buildroot}/usr/lib/systemd/system/uke-swap-ready.service
install -Dm644 "$overlay/40-uke-swap-ready.conf" %{buildroot}/usr/lib/systemd/system/uke-swap-ready.service.d/40-uke-swap-ready.conf
install -Dm644 "$overlay/40-uke-swap-startup.conf" %{buildroot}/usr/lib/systemd/system/uke-control.service.d/40-uke-swap-startup.conf
install -Dm644 "$overlay/40-uke-swap-before-session.conf" %{buildroot}/usr/lib/systemd/system/systemd-user-sessions.service.d/40-uke-swap-before-session.conf
install -Dm644 "$overlay/results.txt" %{buildroot}%{_docdir}/uke-control/swap-ready28/results.txt
install -Dm644 "$overlay/docs/SWAP-STARTUP.md" %{buildroot}%{_docdir}/uke-control/swap-ready28/SWAP-STARTUP.md
# UKE_SWAP_READY28_INSTALL_END
# UKE_FACTORY_INPUTS27_INSTALL_BEGIN
overlay=%{_builddir}/uke-control-factory-inputs
install -Dm644 "$overlay/results.txt" %{buildroot}%{_docdir}/uke-control/factory-inputs27/results.txt
install -Dm644 "$overlay/docs/FACTORY-UPDATE-INPUTS.md" %{buildroot}%{_docdir}/uke-control/factory-inputs27/FACTORY-UPDATE-INPUTS.md
# UKE_FACTORY_INPUTS27_INSTALL_END
# UKE_BOOT_STARTUP26_INSTALL_BEGIN
overlay=%{_builddir}/uke-control-boot-startup
for name in boot-lock setup-cdc super-swap;do
 install -Dm644 "$overlay/$name-results.txt" %{buildroot}%{_docdir}/uke-control/startup26/$name-results.txt
done
# UKE_BOOT_STARTUP26_INSTALL_END
# UKE_SUPER_SWAP25_INSTALL_BEGIN
overlay=%{_builddir}/uke-control-super-swap
install -Dm755 %{_builddir}/ukectl/target/release/uke-super-swap %{buildroot}/usr/libexec/uke-control/super-swap/fastboot-singleboot-layout.sh
for compatibility in early-super-policy.sh inspect-fastboot-super.sh map-fastboot-swap.sh prepare.sh select-uke-super.sh;do
    ln %{buildroot}/usr/libexec/uke-control/super-swap/fastboot-singleboot-layout.sh %{buildroot}/usr/libexec/uke-control/super-swap/"$compatibility"
done
install -Dm644 "$overlay/docs/LOGICAL-SWAP.md" %{buildroot}%{_docdir}/uke-control/LOGICAL-SWAP.md
install -m644 "$overlay/super-swap-results.txt" "$overlay/setup-cdc-results.txt" %{buildroot}%{_docdir}/uke-control/
# UKE_SUPER_SWAP25_INSTALL_END
# UKE_SUPER_BOOT24_INSTALL_BEGIN
overlay=%{_builddir}/uke-control-super-boot
install -Dm644 "$overlay/docs/SUPER-ROOT-BOOT.md" %{buildroot}%{_docdir}/uke-control/SUPER-ROOT-BOOT.md
install -m644 "$overlay/native-results.txt" %{buildroot}%{_docdir}/uke-control/super-boot-native-results.txt
# UKE_SUPER_BOOT24_INSTALL_END
# UKE_SETUP_CDC23_INSTALL_BEGIN
setup=%{_builddir}/uke-control-setup-cdc/packaging
for unit in uke-control-setup-cdc.service uke-control-setup-console.service uke-control-setup-cdc-finish.service uke-control-setup-cdc-finish.path;do
 install -Dm644 "$setup/$unit" "%{buildroot}/usr/lib/systemd/system/$unit"
done
install -Dm644 "$setup/91-uke-control-setup-cdc.rules" %{buildroot}/usr/lib/udev/rules.d/91-uke-control-setup-cdc.rules
install -Dm644 "$setup/81-uke-control-setup-cdc.preset" %{buildroot}/usr/lib/systemd/system-preset/81-uke-control-setup-cdc.preset
# Activation is reserved for an explicitly marked fresh Plasma image.
test ! -e %{buildroot}/etc/uke-control/first-setup-cdc
# UKE_SETUP_CDC23_INSTALL_END
install -Dm644 %{SOURCE156} %{buildroot}%{_datadir}/wireplumber/scripts/uke-microphone.lua
install -Dm755 %{_builddir}/libwireplumber-module-uke-microphone-policy.so %{buildroot}%{_libdir}/wireplumber-0.5/libwireplumber-module-uke-microphone-policy.so
install -Dm644 %{SOURCE157} %{buildroot}%{_datadir}/wireplumber/wireplumber.conf.d/96-uke-microphone-policy.conf
ln -s uke-control %{buildroot}/usr/bin/uke-control-tui
install -Dm644 packaging/uke-control.bash %{buildroot}/usr/share/bash-completion/completions/uke-control
install -Dm755 %{_builddir}/ukectl/target/release/led-broker %{buildroot}/usr/libexec/uke-control/rgb-led
install -Dm755 %{_builddir}/ukectl/target/release/torch-access %{buildroot}/usr/libexec/uke-control/torch-access
install -Dm644 packaging/91-uke-control-torch.rules %{buildroot}/usr/lib/udev/rules.d/91-uke-control-torch.rules
install -Dm644 packaging/org.senemos.Uke.Torch.conf %{buildroot}/usr/share/dbus-1/system.d/org.senemos.Uke.Torch.conf
install -Dm644 packaging/org.senemos.Uke.Torch.service %{buildroot}/usr/share/dbus-1/system-services/org.senemos.Uke.Torch.service
install -Dm644 packaging/org.senemos.uke.torch.policy %{buildroot}/usr/share/polkit-1/actions/org.senemos.uke.torch.policy
install -Dm644 build/selinux/uke_control_rgb.pp %{buildroot}/usr/share/selinux/packages/uke_control_rgb.pp
install -Dm644 packaging/uke-control-rgb.service %{buildroot}/usr/lib/systemd/system/uke-control-rgb.service
install -Dm644 packaging/uke-control-rgb.sysusers %{buildroot}/usr/lib/sysusers.d/uke-control-rgb.conf
install -Dm644 packaging/91-uke-control-rgb.rules %{buildroot}/usr/lib/udev/rules.d/91-uke-control-rgb.rules
install -Dm644 packaging/org.senemos.Uke.Rgb.conf %{buildroot}/usr/share/dbus-1/system.d/org.senemos.Uke.Rgb.conf
install -Dm644 packaging/org.senemos.Uke.Rgb.service %{buildroot}/usr/share/dbus-1/system-services/org.senemos.Uke.Rgb.service
install -Dm644 packaging/org.senemos.uke.rgb.policy %{buildroot}/usr/share/polkit-1/actions/org.senemos.uke.rgb.policy
ln -s ../../bin/uke-control %{buildroot}/usr/libexec/uke-control/packages
install -Dm755 %{_builddir}/ukectl/target/release/resize-system %{buildroot}/usr/libexec/uke-control/resize-system
install -Dm755 %{_builddir}/ukectl/target/release/layout-manager %{buildroot}/usr/libexec/uke-control/layout-manager
ln -s ../../bin/uke-control %{buildroot}%{_libexecdir}/uke-control/uke-content-refresh
ln -s ../../bin/uke-control %{buildroot}%{_libexecdir}/uke-control/uke-iris-record
install -Dm644 packaging/91-uke-control-layout.rules %{buildroot}/usr/lib/udev/rules.d/91-uke-control-layout.rules
sha256sum -c --strict --quiet %{_builddir}/uke-control-boot-charge58/vrr-source.sha256
policy_source=%{_builddir}/uke-control-suspend-dsc-policy
mkdir -p "$policy_source"
tar -xJf %{SOURCE138} -C "$policy_source"
install -Dm755 %{_builddir}/ukectl/target/release/uke-hardware-policy %{buildroot}/usr/libexec/uke-control/hardware-policy
cmp %{_builddir}/ukectl/target/release/uke-hardware-policy %{buildroot}/usr/libexec/uke-control/hardware-policy
install -Dm755 %{_builddir}/ukectl/target/release/uke-vrr-min-load %{buildroot}/usr/libexec/uke-control/vrr-min-load
cmp %{_builddir}/ukectl/target/release/uke-vrr-min-load %{buildroot}/usr/libexec/uke-control/vrr-min-load
install -Dm644 "$policy_source/packaging/uke-control-cpu-sleep.service" %{buildroot}/usr/lib/systemd/system/uke-control-cpu-sleep.service
install -Dm644 "$policy_source/packaging/90-uke-cpu-sleep.conf" %{buildroot}/usr/lib/systemd/system/systemd-suspend.service.d/90-uke-cpu-sleep.conf
install -Dm644 "$policy_source/packaging/org.senemos.uke.hardware-policy.policy" %{buildroot}/usr/share/polkit-1/actions/org.senemos.uke.hardware-policy.policy
install -Dm644 packaging/60-uke-control-vrr.conf %{buildroot}/usr/lib/modprobe.d/60-uke-control-vrr.conf
ln -s ../../bin/uke-control %{buildroot}/usr/libexec/uke-control/tests
ln -s ../../bin/uke-control %{buildroot}/usr/libexec/uke-control/ssc-discovery
ln -s ../../bin/uke-control %{buildroot}/usr/libexec/uke-control/ssc-sample
install -Dm644 packaging/uke-control.service %{buildroot}/usr/lib/systemd/system/uke-control.service
# UKE_UKECTL29_INSTALL_BEGIN
install -Dm755 build/ukectl %{buildroot}/usr/libexec/uke-control/ukectl
ln -s uke-control.service %{buildroot}/usr/lib/systemd/system/ukectl.service
# UKE_UKECTL29_INSTALL_END
install -Dm644 packaging/uke-control-wake.service %{buildroot}/usr/lib/systemd/system/uke-control-wake.service
install -Dm644 packaging/uke-control-cdc.service %{buildroot}/usr/lib/systemd/system/uke-control-cdc.service
install -Dm644 packaging/uke-control-flashlight.service %{buildroot}/usr/lib/systemd/system/uke-control-flashlight.service
install -Dm644 packaging/90-uke-control-cdc.rules %{buildroot}/usr/lib/udev/rules.d/90-uke-control-cdc.rules
install -Dm644 %{SOURCE137} %{buildroot}%{_unitdir}/serial-getty@ttyGS0.service.d/40-uke-serial-reset.conf
install -d %{buildroot}/usr/lib/systemd/system/sleep.target.requires
ln -s ../uke-control-wake.service %{buildroot}/usr/lib/systemd/system/sleep.target.requires/uke-control-wake.service
install -Dm644 packaging/80-uke-control.preset %{buildroot}/usr/lib/systemd/system-preset/80-uke-control.preset
install -Dm644 packaging/uke-control-moisture-notify.service %{buildroot}/usr/lib/systemd/user/uke-control-moisture-notify.service
install -Dm644 packaging/80-uke-control-user.preset %{buildroot}/usr/lib/systemd/user-preset/80-uke-control-user.preset
install -Dm644 packaging/uke-control-tests.desktop %{buildroot}/usr/share/applications/uke-control-tests.desktop
install -d -m700 %{buildroot}/var/lib/uke-control


)


)

contract=%{_builddir}/uke-control-frontend-contract
install -Dm755 %{_builddir}/ukectl/target/release/frontend-request %{buildroot}%{_libexecdir}/uke-control/frontend-request
package_root=$(dirname "$(cat "$contract/library-directory")")
install -Dm755 %{_builddir}/ukectl/target/release/update-status %{buildroot}%{_libexecdir}/uke-control/update-status
install -Dm755 %{_builddir}/ukectl/target/release/set-slot %{buildroot}%{_libexecdir}/uke-control/set-slot
install -Dm644 "$package_root/packaging/org.senemos.uke.update-status.policy" %{buildroot}%{_datadir}/polkit-1/actions/org.senemos.uke.update-status.policy

(
cd "%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102"
install -Dm644 src/profiles/60-uke-security.conf %{buildroot}/usr/lib/sysctl.d/60-uke-security.conf
install -Dm755 %{_builddir}/ukectl/target/release/uke-touchscreen %{buildroot}/usr/libexec/senemos-uke/uke-touchscreen
cmp %{_builddir}/ukectl/target/release/uke-touchscreen %{buildroot}/usr/libexec/senemos-uke/uke-touchscreen
install -Dm755 %{_builddir}/uke-touch-thp/target/release/uke-touch-thp %{buildroot}/usr/libexec/senemos-uke/uke-touch-thp
cmp %{_builddir}/uke-touch-thp/target/release/uke-touch-thp %{buildroot}/usr/libexec/senemos-uke/uke-touch-thp
install -d %{buildroot}/usr/lib/systemd/system
sed 's@ExecStart=/usr/libexec/senemos-uke/uke-touch-thp --daemon@ExecCondition=/usr/libexec/senemos-uke/uke-touchscreen --userspace-needed\nExecStart=/usr/libexec/senemos-uke/uke-touchscreen --daemon@' touch-runtime/legacy/src/units/uke-touchscreen.service > %{buildroot}/usr/lib/systemd/system/uke-touchscreen.service
install -Dm644 touch-runtime/legacy/src/units/80-uke-touchscreen.preset %{buildroot}/usr/lib/systemd/system-preset/80-uke-touchscreen.preset
install -Dm644 touch-runtime/legacy/src/udev/70-uke-touchscreen.rules %{buildroot}/usr/lib/udev/rules.d/70-uke-touchscreen.rules
install -Dm644 touch-runtime/legacy/src/modules-load.d/uke-touchscreen.conf %{buildroot}/usr/lib/modules-load.d/uke-touchscreen.conf
install -Dm644 touch-runtime/legacy/src/modprobe.d/uke-touchscreen.conf %{buildroot}/usr/lib/modprobe.d/uke-touchscreen.conf
install -d %{buildroot}/usr/lib/firmware/novatek/uke
ln -s ../../qcom/uke/touch/csot/normal.bin %{buildroot}/usr/lib/firmware/novatek/uke/nt36532-normal.bin
install -Dm644 src/units/70-uke-chronyd-clock.conf %{buildroot}/usr/lib/systemd/system/chronyd.service.d/70-uke-clock.conf
install -Dm644 src/profiles/uke-system-heap.conf %{buildroot}/usr/lib/modules-load.d/uke-system-heap.conf
install -Dm644 src/udev/72-uke-system-heap.rules %{buildroot}/usr/lib/udev/rules.d/72-uke-system-heap.rules
install -pDm644 src/profiles/clock-epoch %{buildroot}/usr/lib/clock-epoch
install -Dm644 src/units/30-uke-plasmalogin-ready.conf %{buildroot}%{_unitdir}/plasmalogin.service.d/30-uke-native-drm.conf
install -Dm755 %{_builddir}/ukectl/target/release/uke-shutdown-trace %{buildroot}%{_libexecdir}/senemos-uke/uke-shutdown-trace
install -Dm644 src/units/uke-shutdown-trace.service %{buildroot}%{_unitdir}/uke-shutdown-trace.service
install -Dm644 src/units/30-uke-power-profiles-home.conf %{buildroot}%{_unitdir}/power-profiles-daemon.service.d/30-uke-state-home.conf
install -Dm755 %{_builddir}/ukectl/target/release/uke-boot-status %{buildroot}/usr/bin/uke-boot-status
cmp %{_builddir}/ukectl/target/release/uke-boot-status %{buildroot}%{_bindir}/uke-boot-status
install -Dm755 %{_builddir}/ukectl/target/release/uke-native-power-profile-ready %{buildroot}/usr/libexec/senemos-uke/uke-native-power-profile-ready
cmp %{_builddir}/ukectl/target/release/uke-native-power-profile-ready %{buildroot}/usr/libexec/senemos-uke/uke-native-power-profile-ready
install -Dm644 src/units/uke-native-power-profile-ready.service %{buildroot}/usr/lib/systemd/system/uke-native-power-profile-ready.service
install -Dm644 src/profiles/72-uke-native-power-profile.rules %{buildroot}/usr/lib/udev/rules.d/72-uke-native-power-profile.rules
install -Dm755 %{_builddir}/ukectl/target/release/uke-usb-port %{buildroot}/usr/bin/uke-usb-port
cmp %{_builddir}/ukectl/target/release/uke-usb-port %{buildroot}%{_bindir}/uke-usb-port
install -Dm644 src/units/uke-usb-observer.service %{buildroot}/usr/lib/systemd/system/uke-usb-observer.service
install -Dm644 src/profiles/org.senemos.Uke.USB1.conf %{buildroot}/usr/share/dbus-1/system.d/org.senemos.Uke.USB1.conf
install -Dm755 %{_builddir}/ukectl/target/release/uke-wifi-factory %{buildroot}/usr/libexec/senemos-uke/uke-wifi-factory
cmp %{_builddir}/ukectl/target/release/uke-wifi-factory %{buildroot}/usr/libexec/senemos-uke/uke-wifi-factory
install -Dm644 src/units/uke-wifi-factory.service %{buildroot}/usr/lib/systemd/system/uke-wifi-factory.service
install -Dm755 %{_builddir}/ukectl/target/release/uke-bluetooth-address %{buildroot}/usr/libexec/uke-bluetooth-address
cmp %{_builddir}/ukectl/target/release/uke-bluetooth-address %{buildroot}/usr/libexec/uke-bluetooth-address
install -Dm644 packaging/uke-bluetooth-address.service %{buildroot}/usr/lib/systemd/system/uke-bluetooth-address.service
install -Dm644 packaging/70-uke-bluetooth.rules %{buildroot}/usr/lib/udev/rules.d/70-uke-bluetooth.rules
install -d %{buildroot}/usr/share/senemos/boot/uke
install -m644 src/profiles/* %{buildroot}/usr/share/senemos/boot/uke/
install -Dm644 src/units/uke-cdc-acm.service %{buildroot}/usr/lib/systemd/system/uke-cdc-acm.service
install -Dm644 src/units/uke-cdc-shell.service %{buildroot}/usr/lib/systemd/system/uke-cdc-shell.service
install -Dm755 %{_builddir}/ukectl/target/release/uke-usb-network %{buildroot}/usr/libexec/senemos-uke/uke-usb-network
# UKE_USB_RECOVERY31_INSTALL_BEGIN
overlay=%{_builddir}/uke-usb-recovery31
install -Dm644 "$overlay/src/units/uke-usb-recovery.service" %{buildroot}%{_unitdir}/uke-usb-recovery.service
install -d %{buildroot}%{_unitdir}/multi-user.target.wants
ln -s ../uke-usb-recovery.service %{buildroot}%{_unitdir}/multi-user.target.wants/uke-usb-recovery.service
install -Dm644 "$overlay/src/profiles/92-uke-usb-recovery.rules" %{buildroot}%{_udevrulesdir}/92-uke-usb-recovery.rules
install -Dm600 "$overlay/src/profiles/uke-usb-recovery.nmconnection" %{buildroot}/usr/lib/NetworkManager/system-connections/uke-usb-recovery.nmconnection
install -Dm644 "$overlay/src/profiles/uke-recovery.xml" %{buildroot}/usr/lib/firewalld/zones/uke-recovery.xml
install -d "%{buildroot}%{_unitdir}/uke-root-capacity.service.d"
printf '%%s\n' '[Service]' 'StandardOutput=journal' 'StandardError=journal' > "%{buildroot}%{_unitdir}/uke-root-capacity.service.d/20-journal.conf"
install -Dm644 "$overlay/src/profiles/92-uke-usb-recovery.conf" %{buildroot}/usr/lib/NetworkManager/conf.d/92-uke-usb-recovery.conf
# UKE_USB_RECOVERY31_INSTALL_END
install -Dm644 src/profiles/usb-sharing %{buildroot}/etc/senemos/usb-sharing
install -Dm644 src/profiles/80-uke-usb.preset %{buildroot}/usr/lib/systemd/system-preset/80-uke-usb.preset
install -Dm644 src/units/uke-usb-network.service %{buildroot}/usr/lib/systemd/system/uke-usb-network.service
install -Dm644 src/units/uke-usb-network-shell.service %{buildroot}/usr/lib/systemd/system/uke-usb-network-shell.service
install -Dm644 src/profiles/uke-coresight-bringup.conf %{buildroot}/usr/lib/modprobe.d/uke-coresight-bringup.conf
install -Dm755 uke-esp32-cdc %{buildroot}/usr/libexec/senemos-uke/uke-esp32-cdc
install -Dm644 src/units/uke-esp32-cdc-log.service %{buildroot}/usr/lib/systemd/system/uke-esp32-cdc-log.service
install -Dm755 uke-reboot %{buildroot}/usr/bin/uke-reboot
install -Dm755 %{_builddir}/ukectl/target/release/uke-kernel-update %{buildroot}/usr/bin/uke-kernel-update
cmp %{_builddir}/ukectl/target/release/uke-kernel-update %{buildroot}/usr/bin/uke-kernel-update
install -Dm644 src/profiles/rollback.conf %{buildroot}/etc/senemos/rollback.conf
install -Dm644 src/profiles/kernel-update.conf %{buildroot}/etc/senemos/kernel-update.conf
install -Dm644 src/profiles/userdata-update.conf %{buildroot}/etc/senemos/userdata-update.conf
install -Dm644 src/profiles/80-uke-boot.preset %{buildroot}/usr/lib/systemd/system-preset/80-uke-boot.preset
install -Dm644 src/units/uke-userdata-accept.service %{buildroot}/usr/lib/systemd/system/uke-userdata-accept.service
accept_unit=%{buildroot}%{_unitdir}/uke-userdata-accept.service
grep -Fxq Type=exec "$accept_unit"
grep -Fxq TimeoutStartSec=120 "$accept_unit"
sed -i -e s/^Type=exec$/Type=notify/ -e s/^TimeoutStartSec=120$/TimeoutStartSec=360/ -e "/^Wants=/s/$/ uke-userdata-stage.service/" "$accept_unit"
echo 9ff2f9690f9b4b33b5364d081217e55ad6363fd2c81c850092f45e03a8d2c596 "%{SOURCE159}" | sha256sum -c --strict
install -Dm644 %{SOURCE159} %{buildroot}%{_unitdir}/uke-userdata-stage.service
install -Dm644 src/units/uke-userdata-fallback.service %{buildroot}/usr/lib/systemd/system/uke-userdata-fallback.service
install -Dm755 %{_builddir}/ukectl/target/release/uke-install-profile %{buildroot}/usr/libexec/senemos-uke/uke-install-profile
cmp %{_builddir}/ukectl/target/release/uke-install-profile %{buildroot}/usr/libexec/senemos-uke/uke-install-profile
install -Dm644 src/units/75-uke-clock-floor.conf %{buildroot}/usr/lib/systemd/system/chronyd.service.d/75-uke-clock-floor.conf
# UKE_BOOT_STARTUP26_CLOCK_BEGIN
install -m644 %{_builddir}/uke-control-boot-startup/75-uke-clock-floor.conf %{buildroot}/usr/lib/systemd/system/chronyd.service.d/75-uke-clock-floor.conf
# UKE_BOOT_STARTUP26_CLOCK_END
install -Dm644 src/units/uke-install-profile.service %{buildroot}/usr/lib/systemd/system/uke-install-profile.service
install -Dm644 src/units/uke-root-grow.service %{buildroot}/usr/lib/systemd/system/uke-root-grow.service
install -Dm644 src/units/uke-rtc-sync.service %{buildroot}/usr/lib/systemd/system/uke-rtc-sync.service
install -Dm644 src/units/uke-rtc-sync.timer %{buildroot}/usr/lib/systemd/system/uke-rtc-sync.timer
install -Dm755 uke-boot-guard %{buildroot}/usr/libexec/senemos-uke/uke-boot-guard
install -Dm644 src/units/uke-boot-guard.service %{buildroot}/usr/lib/systemd/system/uke-boot-guard.service
install -Dm644 src/profiles/uke-reboot.conf %{buildroot}/usr/lib/modules-load.d/uke-reboot.conf
install -Dm755 src/dracut/93uke-boot-guard/module-setup.sh %{buildroot}/usr/lib/dracut/modules.d/93uke-boot-guard/module-setup.sh
install -d %{buildroot}/usr/lib/systemd/system/sysinit.target.wants %{buildroot}/usr/local/{bin,sbin}
ln -s ../uke-boot-guard.service %{buildroot}/usr/lib/systemd/system/sysinit.target.wants/uke-boot-guard.service
ln -s ../../../usr/bin/uke-reboot %{buildroot}/usr/local/bin/reboot
ln -s ../../../usr/bin/uke-reboot %{buildroot}/usr/local/sbin/reboot


)

install -Dm644 %{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/src/units/uke-rtc-counter-sync.service %{buildroot}/usr/lib/systemd/system/uke-rtc-counter-sync.service
install -Dm644 %{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/src/units/uke-rtc-counter-sync.timer %{buildroot}/usr/lib/systemd/system/uke-rtc-counter-sync.timer

(
mkdir -p '%{_builddir}/uke-control-2.8.1/o82-build/'
cd '%{_builddir}/uke-control-2.8.1/o82-build/'
install -Dpm755 %{_builddir}/ukectl/target/release/uke-o82-color-profile %{buildroot}%{_bindir}/uke-o82-color-profile

)

if test -d '%{buildroot}/usr/bin/uke-reboot' && ! test -L '%{buildroot}/usr/bin/uke-reboot'; then find '%{buildroot}/usr/bin/uke-reboot' -depth -delete; else rm -f -- '%{buildroot}/usr/bin/uke-reboot'; fi
if test -d '%{buildroot}/usr/lib/dracut/modules.d/93uke-boot-guard' && ! test -L '%{buildroot}/usr/lib/dracut/modules.d/93uke-boot-guard'; then find '%{buildroot}/usr/lib/dracut/modules.d/93uke-boot-guard' -depth -delete; else rm -f -- '%{buildroot}/usr/lib/dracut/modules.d/93uke-boot-guard'; fi
if test -d '%{buildroot}/usr/lib/modules-load.d/uke-reboot.conf' && ! test -L '%{buildroot}/usr/lib/modules-load.d/uke-reboot.conf'; then find '%{buildroot}/usr/lib/modules-load.d/uke-reboot.conf' -depth -delete; else rm -f -- '%{buildroot}/usr/lib/modules-load.d/uke-reboot.conf'; fi
if test -d '%{buildroot}/usr/lib/systemd/system/sysinit.target.wants/uke-boot-guard.service' && ! test -L '%{buildroot}/usr/lib/systemd/system/sysinit.target.wants/uke-boot-guard.service'; then find '%{buildroot}/usr/lib/systemd/system/sysinit.target.wants/uke-boot-guard.service' -depth -delete; else rm -f -- '%{buildroot}/usr/lib/systemd/system/sysinit.target.wants/uke-boot-guard.service'; fi
if test -d '%{buildroot}/usr/lib/systemd/system/uke-boot-guard.service' && ! test -L '%{buildroot}/usr/lib/systemd/system/uke-boot-guard.service'; then find '%{buildroot}/usr/lib/systemd/system/uke-boot-guard.service' -depth -delete; else rm -f -- '%{buildroot}/usr/lib/systemd/system/uke-boot-guard.service'; fi
if test -d '%{buildroot}/usr/lib/systemd/system/uke-cdc-shell.service' && ! test -L '%{buildroot}/usr/lib/systemd/system/uke-cdc-shell.service'; then find '%{buildroot}/usr/lib/systemd/system/uke-cdc-shell.service' -depth -delete; else rm -f -- '%{buildroot}/usr/lib/systemd/system/uke-cdc-shell.service'; fi
if test -d '%{buildroot}/usr/lib/systemd/system/uke-esp32-cdc-log.service' && ! test -L '%{buildroot}/usr/lib/systemd/system/uke-esp32-cdc-log.service'; then find '%{buildroot}/usr/lib/systemd/system/uke-esp32-cdc-log.service' -depth -delete; else rm -f -- '%{buildroot}/usr/lib/systemd/system/uke-esp32-cdc-log.service'; fi
if test -d '%{buildroot}/usr/libexec/senemos-uke/uke-boot-guard' && ! test -L '%{buildroot}/usr/libexec/senemos-uke/uke-boot-guard'; then find '%{buildroot}/usr/libexec/senemos-uke/uke-boot-guard' -depth -delete; else rm -f -- '%{buildroot}/usr/libexec/senemos-uke/uke-boot-guard'; fi
if test -d '%{buildroot}/usr/libexec/senemos-uke/uke-esp32-cdc' && ! test -L '%{buildroot}/usr/libexec/senemos-uke/uke-esp32-cdc'; then find '%{buildroot}/usr/libexec/senemos-uke/uke-esp32-cdc' -depth -delete; else rm -f -- '%{buildroot}/usr/libexec/senemos-uke/uke-esp32-cdc'; fi
if test -d '%{buildroot}/usr/local/bin/reboot' && ! test -L '%{buildroot}/usr/local/bin/reboot'; then find '%{buildroot}/usr/local/bin/reboot' -depth -delete; else rm -f -- '%{buildroot}/usr/local/bin/reboot'; fi
if test -d '%{buildroot}/usr/local/sbin/reboot' && ! test -L '%{buildroot}/usr/local/sbin/reboot'; then find '%{buildroot}/usr/local/sbin/reboot' -depth -delete; else rm -f -- '%{buildroot}/usr/local/sbin/reboot'; fi
install -Dm644 %{SOURCE10} %{buildroot}/usr/share/dnf5/libdnf.conf.d/60-uke-filelists.conf

install -Dm755 %{_builddir}/ukectl/target/release/uke-speaker-orientation %{buildroot}/usr/libexec/uke-speaker-orientation
cmp %{_builddir}/ukectl/target/release/uke-speaker-orientation %{buildroot}/usr/libexec/uke-speaker-orientation
install -Dm644 %{_builddir}/uke-control-session/packaging/uke-speaker-orientation.desktop %{buildroot}/etc/xdg/autostart/uke-speaker-orientation.desktop
install -Dm644 %{_builddir}/uke-control-session/docs/SPEAKER-ORIENTATION.md %{buildroot}%{_docdir}/uke-control/SPEAKER-ORIENTATION.md
install -Dm644 %{_builddir}/uke-control-boot-health/BOOT-HEALTH-OBSERVATION.md %{buildroot}%{_docdir}/uke-control/BOOT-HEALTH-OBSERVATION.md
install -Dm644 %{_builddir}/uke-control-critical-rollback/CRITICAL-ROLLBACK.md %{buildroot}%{_docdir}/uke-control/CRITICAL-ROLLBACK.md
install -Dm755 %{_builddir}/ukectl/target/release/brightness-curve %{buildroot}/usr/libexec/uke-control/brightness-curve
install -Dm644 %{_builddir}/uke-control-brightness/packaging/30-uke-brightness-curve.sh %{buildroot}/etc/xdg/plasma-workspace/env/30-uke-brightness-curve.sh
install -Dm644 %{_builddir}/uke-control-brightness/docs/BRIGHTNESS-CURVE.md %{buildroot}%{_docdir}/uke-control/BRIGHTNESS-CURVE.md
test -x %{buildroot}/usr/libexec/uke-control/brightness-curve
sh -n %{buildroot}/etc/xdg/plasma-workspace/env/30-uke-brightness-curve.sh
install -Dm755 %{_builddir}/ukectl/target/speaker-runtime/release/uke-speaker-runtime %{buildroot}/usr/bin/uke-speaker-runtime
cmp %{_builddir}/ukectl/target/speaker-runtime/release/uke-speaker-runtime %{buildroot}/usr/bin/uke-speaker-runtime
install -Dm755 %{_builddir}/ukectl/target/release/uke-speaker-gain-preflight %{buildroot}/usr/bin/uke-speaker-gain-preflight
install -Dm755 %{_builddir}/ukectl/target/speaker-runtime/release/uke-speaker-prepare-data %{buildroot}/usr/libexec/uke-speaker-prepare-data
install -Dm644 %{_builddir}/uke-control-speaker/src/audio/systemd/uke-speaker-provision@.service %{buildroot}/usr/lib/systemd/system/uke-speaker-provision@.service
install -Dm644 %{_builddir}/uke-control-speaker/src/audio/udev/70-uke-speaker-provision.rules %{buildroot}/usr/lib/udev/rules.d/70-uke-speaker-provision.rules
install -Dm644 %{_builddir}/uke-control-speaker-overlay/docs/SPEAKER-RUNTIME-CONSOLIDATION.md %{buildroot}%{_docdir}/uke-control/SPEAKER-RUNTIME-CONSOLIDATION.md
selinux_overlay=%{_builddir}/uke-control-selinux-integration
install -Dm755 %{_builddir}/ukectl/target/release/uke-rpm-unit-migration %{buildroot}/usr/libexec/uke-control/rpm-unit-migration
install -Dm755 %{_builddir}/ukectl/target/release/uke-selinux-kernel-abi %{buildroot}/usr/libexec/uke-control/selinux-kernel-abi
install -Dm644 "$selinux_overlay/docs/SELINUX-ORIGINAL.md" %{buildroot}%{_docdir}/uke-control/SELINUX-ORIGINAL.md

install -Dm644 %{_builddir}/uke-control-closed-cover-health/uke-boot/docs/CLOSED-COVER-HEALTH.md %{buildroot}%{_docdir}/uke-control/CLOSED-COVER-HEALTH.md

journal_order=%{_builddir}/uke-control-journal-boot-order
mkdir -p "$journal_order"
tar -xJf %{SOURCE9000} -C "$journal_order"
bash "$journal_order/install.sh" %{buildroot}
speaker_discovery=%{_builddir}/uke-control-speaker-discovery
mkdir -p "$speaker_discovery"
tar -xJf %{SOURCE9001} -C "$speaker_discovery"
bash "$speaker_discovery/install.sh" %{buildroot}
install -Dm755 %{_builddir}/ukectl/target/release/uke-speaker-discovery %{buildroot}%{_libexecdir}/uke-control/uke-speaker-discovery
%check
%{buildroot}%{_libexecdir}/uke-control/face-unlock check-models %{buildroot}%{_datadir}/uke-control/face-unlock
nm -D --defined-only %{buildroot}%{_pam_moduledir}/pam_uke_face_unlock.so | grep -w pam_sm_authenticate
mi_fc2=%{_builddir}/uke-mi-fc2
udevadm verify --no-summary %{buildroot}%{_udevrulesdir}/76-uke-mi-fc2.rules
unit=%{buildroot}%{_unitdir}/uke-mi-fc2.service
cmp "$mi_fc2/uke-mi-fc2.service" "$unit"
for expected in \
    'BindsTo=sys-subsystem-typec-devices-port0\x2dpartner.device' \
    'After=sys-subsystem-typec-devices-port0\x2dpartner.device' \
    'ConditionPathExists=/dev/uke-mi-fc2' \
    'ConditionPathIsDirectory=/var/lib/uke-mi-fc2/runtime' \
    'ExecStart=%{_libexecdir}/uke-control/uke-mi-fc2-launch' \
    'Type=oneshot' 'NoNewPrivileges=yes'; do
    grep -Fxq "$expected" "$unit"
done
(
    check_dir=$(mktemp -d /tmp/uke-mi-fc2-check.XXXXXXXX)
    trap 'rm -rf -- "$check_dir"' EXIT
    mkdir -m 0700 "$check_dir/runtime"
    sed 's|^ExecStart=.*|ExecStart=%{buildroot}%{_libexecdir}/uke-control/uke-mi-fc2-launch|' \
        "$unit" > "$check_dir/uke-mi-fc2.service"
    XDG_RUNTIME_DIR="$check_dir/runtime" \
        systemd-analyze --user --man=no verify "$check_dir/uke-mi-fc2.service"
    for tool in uke-mi-fc2-launch uke-mi-fc2-fuse; do
        built="$mi_fc2/$tool"
        installed="%{buildroot}%{_libexecdir}/uke-control/$tool"
        test -x "$installed"
        readelf -h "$installed" | grep -E 'Machine:[[:space:]]+AArch64$'
        # RPM post-processing can remove debug sections and ELF comments.
        objcopy -O binary "$built" "$check_dir/built.bin"
        objcopy -O binary "$installed" "$check_dir/installed.bin"
        test -s "$check_dir/built.bin"
        cmp "$check_dir/built.bin" "$check_dir/installed.bin"
        readelf -lW "$built" | sed '/Section to Segment mapping:/,$d' > "$check_dir/built-layout"
        readelf -lW "$installed" | sed '/Section to Segment mapping:/,$d' > "$check_dir/installed-layout"
        test -s "$check_dir/built-layout"
        cmp "$check_dir/built-layout" "$check_dir/installed-layout"
    done
)
cache=%{_builddir}/uke-shader-cache-1.8.0
cmp "$cache/src/uke-shader-cache" %{buildroot}%{_bindir}/uke-shader-cache
bash "$cache/tests/shader-cache.sh" %{buildroot}%{_bindir}/uke-shader-cache
test "$(bash %{buildroot}%{_bindir}/uke-shader-cache --version)" = 'uke-shader-cache 1.8.0'
source=%{_builddir}/media-runtime
%{buildroot}%{_libexecdir}/uke-control/o82-factory-profile --self-test
(cd "$source/waydroid-source/uke-waydroid-integration-0.1.0" && sh uke-waydroid/tests/prepare.sh)
readelf -l %{buildroot}/var/lib/waydroid/overlay/system/bin/uke-vulkan-check | grep -F /system/bin/linker64
while IFS= read -r path; do
  if test -L "$source/payload$path"; then
    test "$(readlink "$source/payload$path")" = "$(readlink "%{buildroot}$path")" || exit 1
  else
    cmp "$source/payload$path" "%{buildroot}$path" || exit 1
  fi
done < "$source/payload-paths"
cmp %{SOURCE190} %{buildroot}%{_bindir}/uke-userspace-rollback
cmp %{SOURCE194} %{buildroot}%{_bindir}/uke-krdp-share
bash -n %{buildroot}%{_bindir}/uke-krdp-share
%{buildroot}%{_bindir}/uke-krdp-share --help | grep -F -- "--minutes"
bash -n %{buildroot}%{_bindir}/uke-userspace-rollback
status=0; %{buildroot}%{_bindir}/uke-userspace-rollback >/dev/null 2>rollback-help.log || status=$?
test "$status" = 64; grep -F "stage OFFLINE_ROOT" rollback-help.log
grep -F "verify OFFLINE_ROOT BUNDLE MANIFEST_SHA256" rollback-help.log
grep -F "repair OFFLINE_ROOT BUNDLE MANIFEST_SHA256" rollback-help.log
grep -F "audit APPROVED_ROOT ARCH RPM_DIR PACKAGE [PACKAGE...]" rollback-help.log
grep -F "capture [--keep-protected] APPROVED_ROOT" rollback-help.log
cmp %{SOURCE184} %{buildroot}%{_bindir}/uke-local-ai
bash -n %{buildroot}%{_bindir}/uke-local-ai
%{buildroot}%{_bindir}/uke-local-ai --help | grep -F "Usage: uke-local-ai"
%{buildroot}%{_bindir}/uke-local-ai --help | grep -F "uke-local-ai chat SOCKET"
%{buildroot}%{_bindir}/uke-local-ai --help | grep -F -- '[--gpu-layers N|auto|all]'
%{buildroot}%{_bindir}/uke-local-ai --help | grep -F -- '[--ctx-size N] [--kv-cache f16|q8_0]'
status=0
%{buildroot}%{_bindir}/uke-local-ai --cpu missing.gguf --ctx-size 0 >local-ai-context-invalid.log 2>&1 || status=$?
test "$status" = 64
grep -Fx 'Choose one positive context size in tokens.' local-ai-context-invalid.log
status=0
%{buildroot}%{_bindir}/uke-local-ai --vulkan missing.gguf --kv-cache q4_0 >local-ai-cache-invalid.log 2>&1 || status=$?
test "$status" = 64
grep -Fx 'Choose f16 or q8_0 for the key/value cache.' local-ai-cache-invalid.log
status=0
%{buildroot}%{_bindir}/uke-local-ai --cpu missing.gguf --gpu-layers 1 >local-ai-invalid.log 2>&1 || status=$?
test "$status" = 64
%{buildroot}%{_bindir}/uke-local-ai chat --help | grep -F -- "[--stream]"
%{__cxx} %{build_cxxflags} -std=c++20 -Wall -Wextra -Werror %{SOURCE182} %{build_ldflags} -o %{_builddir}/uke-psi-background-test
%{_builddir}/uke-psi-background-test
%{buildroot}%{_bindir}/uke-psi-background --help | grep -F 'Usage: uke-psi-background'
cmp %{SOURCE178} %{buildroot}%{_bindir}/uke-damon-cold
bash %{SOURCE179} %{buildroot}%{_bindir}/uke-damon-cold
cmp %{SOURCE175} %{buildroot}%{_bindir}/uke-zram-recompress
bash %{SOURCE176} %{buildroot}%{_bindir}/uke-zram-recompress
for audio_fixture in legacy hold untimed; do
    timeout -k 3s 60s bash %{SOURCE167} %{buildroot}%{_datadir}/wireplumber/scripts/uke-playback-fallback.lua %{buildroot}%{_datadir}/wireplumber/wireplumber.conf.d/97-uke-playback-fallback.conf "$audio_fixture"
done
cmp %{SOURCE160} %{buildroot}%{_bindir}/uke-kwin-fallback
bash %{SOURCE161} %{buildroot}%{_bindir}/uke-kwin-fallback
bash -n %{buildroot}%{_bindir}/uke-fex-vulkan
%{buildroot}%{_bindir}/uke-fex-vulkan --help | grep -F "x86-64 Wayland"
%{buildroot}%{_bindir}/uke-fex-vulkan --help | grep -F -- "--wine-prepare"
%{buildroot}%{_bindir}/uke-fex-vulkan --help | grep -F -- "--workdir"
cmp %{SOURCE163} %{buildroot}%{_datadir}/uke-control/compat/fex-native-vulkan.json
jq -e '.Config.Env == "VK_DRIVER_FILES=/usr/share/vulkan/icd.d/freedreno_icd.x86_64.json" and .ThunksDB == {Vulkan:0, WaylandClient:0, drm:0}' %{SOURCE163}
rustc --edition=2021 --test %{SOURCE155} -o %{_builddir}/wireplumber-microphone-test
%{_builddir}/wireplumber-microphone-test
bash %{SOURCE158} %{buildroot}%{_libdir}/wireplumber-0.5/libwireplumber-module-uke-microphone-policy.so %{_libdir}/wireplumber-0.5
export UKE_SPAWN_COMPAT_OBJECT="%{_builddir}/uke-posix-spawn.o"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="%{_builddir}/uke-posix-spawn-linker"
find %{buildroot} -type f -perm -111 -print0 | while IFS= read -r -d "" file; do
    if readelf --dyn-syms -W "$file" > installed-runtime.symbols 2>/dev/null; then
        if grep -E "UND.*@GLIBC_2[.]45([[:space:]]|$)" installed-runtime.symbols; then exit 1; fi
    fi
done
readelf --dyn-syms -W %{buildroot}%{_bindir}/uke-control | grep "UND.*posix_spawn_file_actions_addchdir_np@GLIBC_2[.]29"
printf "Uke Control installed ELF files use the stable glibc spawn ABI.\n"
(
speaker_discovery=%{_builddir}/uke-control-speaker-discovery
witness=$(mktemp -d)
trap 'find "$witness" -depth -delete' EXIT
rule=usr/lib/udev/rules.d/99-uke-speaker-discovery.rules
provision=usr/lib/udev/rules.d/70-uke-speaker-provision.rules
helper=usr/libexec/uke-control/uke-speaker-discovery
cmp "$speaker_discovery/${rule##*/}" "%{buildroot}/$rule"
install -Dm644 "%{buildroot}/$rule" "$witness/$rule"
install -Dm644 "%{buildroot}/$provision" "$witness/$provision"
install -Dm755 "$speaker_discovery/${helper##*/}" "$witness/$helper"
bash "$speaker_discovery/check.sh" "$witness"
cd %{_builddir}/ukectl
cargo test --offline --target-dir target --bin uke-speaker-discovery -- --nocapture
status=0
"%{buildroot}/$helper" controlC7/uevent || status=$?
test "$status" -eq 64
readelf -h "%{buildroot}/$helper" | grep -E 'Machine:.*AArch64'
readelf -d "%{buildroot}/$helper" > speaker-discovery-linkage.txt
! grep -F 'libstdc++' speaker-discovery-linkage.txt
printf 'Rust speaker discovery and original Fedora udev lifecycle fixtures passed\n'
)
test "$(readlink %{buildroot}/usr/lib/systemd/system/sysinit.target.wants/uke-clock-restore.service)" = ../uke-clock-restore.service
cmp %{_builddir}/uke-control-journal-boot-order/uke-clock-restore.service %{buildroot}/usr/lib/systemd/system/uke-clock-restore.service
bash %{_builddir}/uke-control-startup-fixes/check-audio-reprobe.sh %{_builddir}/uke-control-startup-fixes/uke-control-audio-reprobe
(
cd %{_builddir}/ukectl
cargo test --offline --target-dir target --bin uke-control-audio-reprobe -- --nocapture
readelf -h %{buildroot}%{_libexecdir}/uke-control-audio-reprobe | grep -E 'Machine:.*AArch64'
readelf -d %{buildroot}%{_libexecdir}/uke-control-audio-reprobe > audio-reprobe-linkage.txt
if grep -F 'libstdc++' audio-reprobe-linkage.txt; then exit 1; fi
printf 'Rust audio reprobe fixtures and installed linkage passed\n'
)
test "$(readlink %{buildroot}%{_userunitdir}/graphical-session.target.wants/uke-control-audio-reprobe.timer)" = ../uke-control-audio-reprobe.timer
grep -Fx 'BindsTo=sys-subsystem-power_supply-devices-qcom\x2dbattmgr\x2dbat.device sys-subsystem-power_supply-devices-qcom\x2dbattmgr\x2dusb.device' %{buildroot}%{_unitdir}/uke-charge-protection.service
generator=%{buildroot}%{_prefix}/lib/systemd/system-generators/uke-offline-target-generator
 test -x "$generator"
 readelf -h "$generator" | grep -E 'Machine:.*AArch64'
 readelf -d "$generator" > offline-generator-linkage.txt
 if grep -F 'libstdc++' offline-generator-linkage.txt; then exit 1; fi
 if "$generator"; then exit 1; else test "$?" = 2; fi
test -x %{buildroot}%{_libexecdir}/uke-offline-charge
test -f %{buildroot}%{_unitdir}/uke-offline-charge.target
grep -Fx 'ConditionPathExists=/run/uke-offline-charge' %{buildroot}%{_unitdir}/uke-offline-charge.service
bash %{_builddir}/uke-offline-target-v1/tests/offline-target.sh
bash %{_builddir}/uke-offline-target-v1/tests/offline-boot-contract.sh
bash %{_builddir}/uke-control-suspend-dsc-policy/tests/hardware-sleep-policy.sh %{_builddir}/uke-control-suspend-dsc-policy/packaging
(
cd %{_builddir}/ukectl
cargo test --offline --target-dir target --bin uke-vrr-min-load --bin uke-hardware-policy -- --nocapture
for helper in vrr-min-load hardware-policy; do
    file=%{buildroot}%{_libexecdir}/uke-control/$helper
    readelf -h "$file" | grep -E 'Machine:.*AArch64'
    readelf -d "$file" > suspend-display-linkage.txt
    if grep -F 'libstdc++' suspend-display-linkage.txt; then exit 1; fi
done
if %{buildroot}%{_libexecdir}/uke-control/hardware-policy cpu-offline --force > hardware-refused.out 2> hardware-refused.err; then exit 1; else test "$?" = 64; fi
test ! -s hardware-refused.out
grep -Fx 'Invalid hardware policy command' hardware-refused.err
printf 'Rust suspend and display loader fixtures and installed linkage passed\n'
)
(
cd %{_builddir}/uke-control-display-dock
%{__cxx} %{build_cxxflags} -std=c++20 -Wall -Wextra -Werror -UNDEBUG -Isrc tests/dock-layout.cpp src/dock-layout.cpp %{build_ldflags} -o dock-layout
./dock-layout
sed -n '/^bool wayland_socket(/,/^std::optional<std::string> doctor(/p' src/dock-desktop.cpp | sed '$d' > production-endpoint
sed -n '/^bool wayland_socket(/,/^#include <csignal>/p' tests/wayland-manager-test.cpp | sed '$d' > tested-endpoint
cmp production-endpoint tested-endpoint
%{__cxx} %{build_cxxflags} -std=c++20 -Wall -Wextra -Werror -UNDEBUG $(pkg-config --cflags libsystemd) tests/wayland-manager-test.cpp %{build_ldflags} $(pkg-config --libs libsystemd) -o dock-readiness
runtime=$(mktemp -d /tmp/uke-wayland.XXXXXXXX)
trap 'rmdir -- "$runtime"' EXIT
timeout 20s dbus-run-session -- ./dock-readiness "$runtime"
test "$(readlink %{buildroot}%{_userunitdir}/graphical-session.target.wants/uke-control-display-dock.service)" = ../uke-control-display-dock.service
printf 'Uke display dock layout policy and session activation passed.\n'
)
(
cd %{_builddir}/ukectl
%{__cc} %{build_cflags} -std=gnu17 -UNDEBUG -Wall -Wextra -Werror \
    tests/display-dock-bus-fixture.c %{build_ldflags} $(pkg-config --cflags --libs libsystemd) -o display-dock-fixture
cargo test --offline --target-dir target --lib dock:: -- --nocapture
UKE_DISPLAY_DOCK_FIXTURE="$PWD/display-dock-fixture" timeout 25s dbus-run-session -- \
    cargo test --offline --target-dir target --lib private_bus_preserves_mutter_serial_verification_and_plasma_socket_admission -- --ignored --nocapture
cmp %{_builddir}/uke-control-display-dock/packaging/uke-control-display-dock.service %{buildroot}%{_userunitdir}/uke-control-display-dock.service
readelf -h %{buildroot}%{_libexecdir}/uke-control/display-dock | grep -E 'Machine:.*AArch64'
readelf -d %{buildroot}%{_libexecdir}/uke-control/display-dock > display-dock-rust-linkage.txt
if grep -E 'libstdc\+\+|libQt6' display-dock-rust-linkage.txt; then exit 1; fi
printf 'Rust display dock fixtures and installed linkage passed\n'
)
(
cd %{_builddir}/uke-control-boot-notify
%{__cxx} %{build_cxxflags} -std=c++20 -Wall -Wextra -Werror -UNDEBUG $(pkg-config --cflags libsystemd) tests/boot-notify-bus.cpp %{build_ldflags} $(pkg-config --libs libsystemd) -pthread -o boot-notify-bus
timeout 20s dbus-run-session -- ./boot-notify-bus
test "$(readlink %{buildroot}%{_userunitdir}/graphical-session.target.wants/uke-boot-notify.service)" = ../uke-boot-notify.service
test "$(readlink %{buildroot}%{_userunitdir}/graphical-session.target.wants/uke-boot-notify.path)" = ../uke-boot-notify.path
test "$(stat -c %%a %{buildroot}%{_sharedstatedir}/senemos/kernel-notifications)" = 755
)
artifact=%{buildroot}/usr/bin/ukectl
LD_LIBRARY_PATH=%{buildroot}%{_libdir} "$artifact" display cvt-rb3 3840 2160 119.88 --json | jq -e '.standard == "CVT-RB3" and .clock_khz == 1074729 and .vertical.total == 2287'
LD_LIBRARY_PATH=%{buildroot}%{_libdir} "$artifact" display cvt-rb3 1366 768 59.94 520 16 --json | jq -e '.horizontal.active == 1360 and .horizontal.total == 1456'
rc=0
LD_LIBRARY_PATH=%{buildroot}%{_libdir} "$artifact" display cvt-rb3 1920 1080 nan || rc=$?
test "$rc" = 64
(
control=%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1
cd "$control"
g++ -O2 -std=c++20 -Wall -Wextra -Werror -UNDEBUG -Isrc tests/plymouth-handoff.cpp -o build/test-plymouth-handoff
build/test-plymouth-handoff
cmp packaging/50-uke-display-handoff.conf %{buildroot}%{_unitdir}/plymouth-quit.service.d/50-uke-display-handoff.conf
cmp packaging/50-uke-display-handoff-wait.conf %{buildroot}%{_unitdir}/plymouth-quit-wait.service.d/50-uke-display-handoff.conf
artifact=%{buildroot}/usr/bin/ukectl
if env -u NOTIFY_SOCKET LD_LIBRARY_PATH=%{buildroot}%{_libdir} "$artifact" plymouth-handoff; then
    exit 1
else
    test "$?" = 1
fi
env -u SERVICE_RESULT LD_LIBRARY_PATH=%{buildroot}%{_libdir} "$artifact" plymouth-handoff-recover
)
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control firmware --help | grep -Ex " +uke-control firmware cdsp-probe"
(
test "$(id -u)" != 0
set +e
output=$(LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/ukectl firmware cdsp-probe 2>&1)
result=$?
set -e
test "$result" = 1
grep -Fq "CDSP FastRPC diagnostics require root" <<< "$output"
)
cdsp=%{_builddir}/uke-cdsp-normal-firmware
reference=%{_builddir}/ukectl/target/release/uke-cdsp-pogo-firmware
grep -F 'Normal ABI source-family checks' "$cdsp/qualification.txt"
(
cd %{_builddir}/ukectl
cargo test --offline --target-dir target --lib managed_firmware:: -- --nocapture
%{__cc} %{build_cflags} -std=c11 -Wall -Wextra -Werror -fsyntax-only tests/cdsp-firmware-loop-abi.c
readelf -h "$reference" | grep -E 'Machine:.*AArch64'
readelf -d "$reference" > firmware-linkage.txt
if grep -Fq 'libstdc++.so' firmware-linkage.txt; then exit 1; fi
bash tests/cdsp-firmware-command-parity.sh "$cdsp/replay/helper" "$reference"
)
test -x %{buildroot}/usr/bin/ukectl
test ! -L %{buildroot}/usr/bin/uke-control
# UKE_USB_RECOVERY31_CHECK_BEGIN
(
overlay=%{_builddir}/uke-usb-recovery31
udevadm verify "%{buildroot}%{_udevrulesdir}/92-uke-usb-recovery.rules"
test "$(readlink %{buildroot}%{_unitdir}/multi-user.target.wants/uke-usb-recovery.service)" = ../uke-usb-recovery.service
test "$(stat -c '%%a' %{buildroot}/usr/lib/NetworkManager/system-connections/uke-usb-recovery.nmconnection)" = 600
cmp "$overlay/src/profiles/92-uke-usb-recovery.conf" %{buildroot}/usr/lib/NetworkManager/conf.d/92-uke-usb-recovery.conf
cmp "$overlay/src/profiles/uke-usb-recovery.nmconnection" %{buildroot}/usr/lib/NetworkManager/system-connections/uke-usb-recovery.nmconnection
cmp "$overlay/src/profiles/uke-recovery.xml" %{buildroot}/usr/lib/firewalld/zones/uke-recovery.xml
cmp "$overlay/src/units/uke-usb-recovery.service" %{buildroot}%{_unitdir}/uke-usb-recovery.service
test ! -e %{buildroot}/etc/senemos/usb-recovery
)
printf '%%s\n' '[Service]' 'StandardOutput=journal' 'StandardError=journal' | cmp - "%{buildroot}%{_unitdir}/uke-root-capacity.service.d/20-journal.conf"
(
usb=%{buildroot}/usr/libexec/senemos-uke/uke-usb-network
readelf -h "$usb" | grep -F AArch64
readelf -d "$usb" > native-usb-gadget-linkage.txt
if grep -F libstdc++ native-usb-gadget-linkage.txt; then exit 1; fi
test "$(id -u)" != 0
status=0
"$usb" recovery-sync > native-usb-gadget-refusal.txt 2>&1 || status=$?
test "$status" = 1
grep -Fx "USB gadget management requires root" native-usb-gadget-refusal.txt
printf 'Native installed USB gadget preserves the existing privileged command path.\n'
)
# UKE_USB_RECOVERY31_CHECK_END
# UKE_UKECTL29_CHECK_BEGIN
(
cd %{_builddir}/ukectl
UKE_RESIZE_TEST_F2FS=1 UKE_CONTROL_INSTALLED=%{buildroot}/usr/bin/uke-control cargo test --offline --target-dir target
bash tests/check-installed-startup.sh %{buildroot}
mapfile -t legacy < <(find "%{_builddir}/uke-control-2.8.1/work" -type f -path "*/build/uke-control")
test ${#legacy[@]} = 1
    bash tests/check-installed-cli.sh %{buildroot} %{uke_control_version} "${legacy[0]}" --integrated-terminal
cmp %{buildroot}%{_unitdir}/uke-background.slice %{buildroot}%{_userunitdir}/uke-background.slice
runtime=$(mktemp -d)
trap 'rm -r -- "$runtime"' EXIT
XDG_RUNTIME_DIR="$runtime" systemd-analyze --user --recursive-errors=yes --man=no verify %{buildroot}%{_userunitdir}/uke-background.slice
grep -Fx Delegate=io %{buildroot}%{_unitdir}/user@.service.d/60-uke-background-io.conf
)
# UKE_UKECTL29_CHECK_END
# UKE_ROOT_CAPACITY54_CHECK_BEGIN
(
set -Eeuo pipefail
test "$(id -u)" != 0
helper=%{buildroot}%{_libexecdir}/uke-control/ukectl
readelf -d "$helper" | grep -F libext2fs.so.
readelf -d "$helper" | grep -F libmount.so.
result=0
output=$(LD_LIBRARY_PATH=%{buildroot}%{_libdir} "$helper" verify-root-capacity 2>&1) || result=$?
test "$result" = 1
grep -Fq "Root privileges required for capacity verification" <<< "$output"
)
# UKE_ROOT_CAPACITY54_CHECK_END
# UKE_SWAP_READY28_CHECK_BEGIN
test "$(grep -c '^PASS: actual swap startup' %{buildroot}%{_docdir}/uke-control/swap-ready28/results.txt)" = 4
cmp %{_builddir}/uke-control-swap-ready/results.txt %{buildroot}%{_docdir}/uke-control/swap-ready28/results.txt
grep -Fxq 'ExecStart=/usr/bin/uke-control swap ready' %{buildroot}/usr/lib/systemd/system/uke-swap-ready.service.d/40-uke-swap-ready.conf
! grep -q '^ExecStart=' %{buildroot}/usr/lib/systemd/system/uke-control.service.d/40-uke-swap-startup.conf
# UKE_SWAP_READY28_CHECK_END
# UKE_FACTORY_INPUTS27_CHECK_BEGIN
test "$(grep -c '^PASS: actual factory input:' %{buildroot}%{_docdir}/uke-control/factory-inputs27/results.txt)" = 8
cmp %{_builddir}/uke-control-factory-inputs/results.txt %{buildroot}%{_docdir}/uke-control/factory-inputs27/results.txt
# UKE_FACTORY_INPUTS27_CHECK_END
# UKE_BOOT_STARTUP26_CHECK_BEGIN
cmp %{_builddir}/uke-control-journal-boot-order/75-uke-clock-floor.conf %{buildroot}/usr/lib/systemd/system/chronyd.service.d/75-uke-clock-floor.conf
grep -Fx 'StateDirectory=senemos/installation' %{buildroot}/usr/lib/systemd/system/chronyd.service.d/75-uke-clock-floor.conf
grep -Fx 'StateDirectoryMode=0700' %{buildroot}/usr/lib/systemd/system/chronyd.service.d/75-uke-clock-floor.conf
for name in boot-lock setup-cdc super-swap;do
 cmp %{_builddir}/uke-control-boot-startup/$name-results.txt %{buildroot}%{_docdir}/uke-control/startup26/$name-results.txt
done
# UKE_BOOT_STARTUP26_CHECK_END
# UKE_SUPER_SWAP25_CHECK_BEGIN
(
test "$(id -u)" != 0
set +e
output=$(%{buildroot}/usr/libexec/uke-control/super-swap/prepare.sh --prepare 2>&1)
status=$?
set -e
test "$status" = 1
printf '%s\n' "$output" | grep -Fx 'UKE_SUPER_SWAP_REJECTED: root required'
cmp %{_builddir}/uke-control-super-swap/super-swap-results.txt %{buildroot}%{_docdir}/uke-control/super-swap-results.txt
)
# UKE_SUPER_SWAP25_CHECK_END
# UKE_SUPER_BOOT24_CHECK_BEGIN
(
test "$(id -u)" != 0
set +e
output=$(%{buildroot}/usr/bin/uke-kernel-update derive-slot-image /missing /missing a 2>&1)
status=$?
set -e
test "$status" = 1
printf '%s\n' "$output" | grep -Fx 'uke-kernel-update: Root privileges are required'
cmp %{_builddir}/uke-control-super-boot/native-results.txt %{buildroot}%{_docdir}/uke-control/super-boot-native-results.txt
)
# UKE_SUPER_BOOT24_CHECK_END
# UKE_NATIVE_KERNEL_UPDATER21_CHECK_BEGIN
(
helper=%{buildroot}/usr/bin/uke-kernel-update
readelf -h "$helper" | grep -F AArch64
readelf -d "$helper" > native-kernel-updater.linkage
grep -F '[libfdisk.so.1]' native-kernel-updater.linkage
grep -F '[libsystemd.so.0]' native-kernel-updater.linkage
! grep -F 'libstdc++' native-kernel-updater.linkage
for action in boot-watch boot-stage fallback-watch fallback auto check-auto enable-seamless-policy migrate-automatic-policy; do
    status=0
    output=$("$helper" "$action" 2>&1) || status=$?
    test "$status" -eq 1
    test "$output" = 'uke-kernel-update: Root privileges are required'
done
test ! -e /etc/senemos/rollback.conf
"$helper" rollback-policy status | grep -Fx '{"schema_version":1,"rollback_mode":"enforced","automatic_fallback":true,"critical_fallback":true,"ordinary_failure_fallback":true,"health_observation":true,"automatic_acceptance":true,"default_mode":"enforced"}'
grep -Fx 'ExecStart=/usr/bin/uke-kernel-update boot-watch' %{buildroot}%{_unitdir}/uke-userdata-accept.service
grep -Fx Type=notify %{buildroot}%{_unitdir}/uke-userdata-accept.service
grep -Fx TimeoutStartSec=360 %{buildroot}%{_unitdir}/uke-userdata-accept.service
grep -E "^Wants=.* uke-userdata-stage[.]service$" %{buildroot}%{_unitdir}/uke-userdata-accept.service
stage_unit=%{buildroot}%{_unitdir}/uke-userdata-stage.service
grep -Fx "ExecStart=/usr/bin/uke-kernel-update boot-stage" "$stage_unit"
grep -Fx "After=uke-userdata-accept.service" "$stage_unit"
grep -Fx "Requisite=uke-userdata-accept.service" "$stage_unit"
if grep -Eq "^(OnFailure|Restart)=" "$stage_unit"; then exit 1; fi
grep -Fx 'ExecStart=/usr/bin/uke-kernel-update fallback-watch' %{buildroot}%{_unitdir}/uke-userdata-fallback.service.d/50-uke-boot-notify.conf
cd %{_builddir}/ukectl
cargo test --offline --target-dir target --lib kernel_update:: -- --nocapture
cargo test --offline --target-dir target --lib diagnostic_events:: -- --nocapture
cargo test --offline --target-dir target --lib sensors::tests:: -- --nocapture
cargo test --offline --target-dir target --lib refresh::tests:: -- --nocapture
cargo test --offline --target-dir target --lib diagnostic::tests::keeps_safe_collector_arguments_and_exact_native_reentry_points -- --exact --nocapture
cargo test --offline --target-dir target --lib battery::pen:: -- --nocapture
cargo test --offline --target-dir target --lib pen_dock:: -- --nocapture
cargo test --offline --target-dir target --lib io_budget:: -- --nocapture
cargo test --offline --target-dir target --test public_cli background_copy_requires_one_source_one_new_destination_and_applied_limits -- --exact --nocapture
cargo test --offline --target-dir target --lib uvc_webcam:: -- --nocapture
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control io-budget --help | grep -F -- "--limits READ_MB_S WRITE_MB_S READ_IOPS WRITE_IOPS"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control io-budget --help | grep -F -- "--device-limits /dev/DEVICE READ_MB_S WRITE_MB_S READ_IOPS WRITE_IOPS"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control io-budget --help | grep -F -- "--path-limits FILE_OR_DIRECTORY READ_MB_S WRITE_MB_S READ_IOPS WRITE_IOPS"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control io-budget --help | grep -F -- "io-budget archive [--limits READ_MB_S WRITE_MB_S READ_IOPS WRITE_IOPS] -- DIRECTORY NEW-TAR"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control video usb-webcam --help | grep -F -- "--screen"
cargo test --offline --target-dir target --lib cec:: -- --nocapture
cargo test --offline --target-dir target --lib report::graphics:: -- --nocapture
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control cec --help | grep -F "cec active-source /dev/cecN"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control cec --help | grep -F "cec power-status /dev/cecN"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control cec --help | grep -F "cec tv-name /dev/cecN"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control cec --help | grep -F "cec audio-status /dev/cecN"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control report --help | grep -F "report show DIRECTORY [--json]"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control report --help | grep -F "component outcomes"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control report --help | grep -F "UFS and USB error totals are snapshots"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control report --help | grep -F "Collection outcomes show regressions, recoveries and missing records"
cargo test --offline --target-dir target --lib hdr_convert:: -- --nocapture
cargo test --offline --target-dir target --lib media_output:: -- --nocapture
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control battery --help | grep -F "uke-control battery pen-dock"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control video hdr-to-sdr --help | grep -Fx "ukectl video hdr-to-sdr INPUT NEW_OUTPUT.mkv|NEW_OUTPUT.webm"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control video hdr-to-sdr --help | grep -Fx "ukectl video hdr-to-sdr INPUT NEW_OUTPUT.mkv --iris-h264 BITRATE_KBPS"
cargo test --offline --target-dir target --lib display::plan:: -- --nocapture
cargo test --offline --target-dir target --lib hardware::ufs:: -- --nocapture
cargo test --offline --target-dir target --lib hardware::variant:: -- --nocapture
cargo test --offline --target-dir target --lib report:: -- --nocapture
cargo test --offline --target-dir target --lib offline_charge:: -- --nocapture
cargo test --offline --target-dir target --lib display:: -- --nocapture
cargo test --offline --target-dir target --lib link::runtime_pm:: -- --nocapture
cargo test --offline --target-dir target --lib hardware::runtime_pm:: -- --nocapture
cargo test --offline --target-dir target --lib audio_monitor:: -- --nocapture
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control audio monitor --help | grep -F "audio monitor SOURCE_SERIAL SINK_SERIAL"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control ethernet --help | grep -F "ethernet autosuspend"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control hardware --help | grep -F "hardware ufs-health"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control hardware --help | grep -F "hardware ufs-health sample MILLISECONDS"
cargo test --offline --target-dir target --lib usb_gadget:: -- --nocapture
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control battery --help | grep -F "battery pen"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control usb --help | grep -F "usb pen-share"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control usb --help | grep -F "usb webcam on|off"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control usb --help | grep -F "usb maintenance on|off"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control display --help | grep -F "display plan [8|10] [--without CONNECTOR_ID ...]"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control display --help | grep -F "content-refresh [--input-grace SECONDS] follow"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control diagnostics --help | grep -F "uke-control diagnostics boot-events --json"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control update --help | grep -F "uke-control update health [current|previous] [--json]"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control --version | grep -Fx "uke-control %{uke_control_version}"
LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control video iris-record --help | grep -F -- '[--cyclic-refresh FRAMES]'
(
cd %{_builddir}/ukectl
cargo test --offline --target-dir target --lib iris_record:: -- --nocapture
)
echo 'Native updater CLI, signed unit arguments and AArch64 linkage verified'
)
# UKE_NATIVE_KERNEL_UPDATER21_CHECK_END
# UKE_SETUP_CDC23_CHECK_BEGIN
(
test "$(id -u)" != 0
set +e
output=$(LD_LIBRARY_PATH=%{buildroot}/usr/lib64 %{buildroot}/usr/bin/ukectl setup-cdc apply --json 2>&1)
status=$?
set -e
test "$status" = 1
printf '%s' "$output" | jq -e 'tostring | contains("Setup CDC requires root")' >/dev/null
for unit in uke-control-setup-cdc.service uke-control-setup-console.service uke-control-setup-cdc-finish.service uke-control-setup-cdc-finish.path;do
 cmp "%{_builddir}/uke-control-setup-cdc/packaging/$unit" "%{buildroot}/usr/lib/systemd/system/$unit"
done
test ! -e %{buildroot}/etc/uke-control/first-setup-cdc
)
# UKE_SETUP_CDC23_CHECK_END
# UKE_BOOT_IDENTITY22_CHECK_BEGIN
bash %{SOURCE73} "%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102" %{buildroot}/usr/bin/uke-boot-status
# UKE_BOOT_IDENTITY22_CHECK_END
(
boot=%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102
proof=%{_builddir}/uke-boot-legacy-rust
mkdir -p "$proof/tests"
sed '/^c++ /c\install -m755 "$UKE_BOOT_STATUS" build/tests/uke-boot-status' "$boot/tests/boot-status.sh" > "$proof/tests/boot-status.sh"
UKE_BOOT_STATUS=%{buildroot}%{_bindir}/uke-boot-status bash "$proof/tests/boot-status.sh"
)
(
cd %{_builddir}/ukectl
%{__cc} %{build_cflags} -std=gnu17 -Wall -Wextra -Werror -UNDEBUG $(pkg-config --cflags libsystemd) tests/boot-notify-fixture.c %{build_ldflags} $(pkg-config --libs libsystemd) -o notify-fixture
cargo test --offline --target-dir target --lib boot_notice_native_bus --no-run
UKE_BOOT_NOTIFY_FIXTURE="$PWD/notify-fixture" timeout 24s dbus-run-session -- cargo test --offline --target-dir target --lib boot_notice_native_bus -- --ignored --nocapture
for file in %{buildroot}%{_libexecdir}/uke-control/boot-notify %{buildroot}%{_bindir}/uke-boot-status; do
    readelf -h "$file" | grep -E 'Machine:.*AArch64'
    readelf -d "$file" > boot-rust-linkage.txt
    if grep -F 'libstdc++' boot-rust-linkage.txt; then exit 1; fi
done
)
(
cd %{_builddir}/ukectl
boot=%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102
%{__cxx} %{build_cxxflags} -std=c++17 -Wall -Wextra -Werror $(pkg-config --cflags libsystemd libdrm) "$boot/src/usb-port.cpp" %{build_ldflags} $(pkg-config --libs libsystemd libdrm) -o usb-reference
%{__cc} %{build_cflags} -std=gnu17 -Wall -Wextra -Werror -UNDEBUG -shared -fPIC $(pkg-config --cflags libsystemd libdrm) tests/usb-drm-fixture.c %{build_ldflags} -o usb-drm-fixture.so
cargo test --offline --target-dir target --lib --no-run --message-format=json > usb-rust-tests.json
binary=$(jq -er 'select(.reason == "compiler-artifact" and .target.name == "ukectl" and .target.kind == ["lib"] and .profile.test and .executable != null).executable' usb-rust-tests.json)
test -x "$binary"
bash tests/check-usb-port.sh %{buildroot}%{_bindir}/uke-usb-port ./usb-reference "$binary" ./usb-drm-fixture.so
for path in %{buildroot}%{_bindir}/uke-usb-port %{buildroot}%{_bindir}/uke-nfc-tag; do
    readelf -h "$path" | grep -E 'Machine:.*AArch64'
    readelf -d "$path" > usb-nfc-linkage.txt
    if grep -F 'libstdc++' usb-nfc-linkage.txt; then exit 1; fi
done
)
# UKE_USB_API_OUTPUT_CHECK_BEGIN
printf '%s  %s\n' "$(jq -er .fixture_sha256 %{SOURCE69})" %{SOURCE70} \
 "$(jq -er .parent.runtime_sha256 %{SOURCE69})" %{SOURCE71} | sha256sum -c --strict --quiet -
# UKE_PIDFD30_CHECK_BEGIN
sed -e '/^#include <fcntl.h>$/a #include <limits>' -e '/^#include <stdexcept>$/a #include <sys/syscall.h>' \
    %{SOURCE70} > %{_builddir}/uke-control-pidfd30/rpm-api-output.sh
bash %{_builddir}/uke-control-pidfd30/rpm-api-output.sh "%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1" %{SOURCE71}
# UKE_PIDFD30_CHECK_END
# UKE_USB_API_OUTPUT_CHECK_END
(
%set_build_flags
cd %{_builddir}/uke-control-motion/uke-control
make -f packaging/motion.mk CXXFLAGS="$CXXFLAGS -std=c++20 -Wall -Wextra -Werror" LDFLAGS="$LDFLAGS" check
make -f packaging/motion.mk CXX=clang++ motion_out=build/motion-clang CXXFLAGS="-O1 -g -std=c++20 -Wall -Wextra -Werror -fsanitize=address,undefined -fno-sanitize-recover=all" LDFLAGS="-fsanitize=address,undefined" check
echo 641614d871fc5bdbdc963d09728834448e94ad8aa5bfb36b9b7a927b60aebd5a "%{SOURCE151}" | sha256sum -c --strict
bash tests/motion-lifecycle.sh --data-only "%{SOURCE151}"
)
(
%set_build_flags
cd %{_builddir}/ukectl
%{__cc} %{build_cflags} -std=gnu17 -UNDEBUG -Wall -Wextra -Werror \
    tests/motion-rust-bus-fixture.c %{build_ldflags} $(pkg-config --cflags --libs libsystemd) -o motion-bus-fixture
cargo test --offline --target-dir target --lib motion:: -- --nocapture
UKE_MOTION_BUS_FIXTURE="$PWD/motion-bus-fixture" timeout 25s dbus-run-session -- \
    cargo test --offline --target-dir target --lib motion::broker::tests::private_bus_preserves_claim_authorization_and_unicast -- --ignored --nocapture
readelf -d %{buildroot}/usr/libexec/uke-control/motion > motion-rust-linkage.txt
if grep -F 'libstdc++' motion-rust-linkage.txt; then exit 1; fi
printf 'Rust Motion1 fixtures and installed linkage passed\n'
)
bash '%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/tests/closed-cover-health.sh'
bash %{_builddir}/ukectl/tests/native-helpers-payload.sh %{_builddir}/ukectl %{buildroot} %{_specdir}/uke-control.spec \
    %{_builddir}/uke-control-motion/uke-control %{_builddir}/uke-control-selinux-integration %{SOURCE65} %{version}
bash %{_builddir}/ukectl/tests/rpm-unit-migration-payload.sh %{_builddir}/ukectl %{buildroot} %{_specdir}/uke-control.spec
(
qcomtee=%{_builddir}/uke-qcomtee-fedora-sdk
export PKG_CONFIG_PATH="$qcomtee/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
export LD_LIBRARY_PATH="$qcomtee%{_libdir}${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
bash %{_builddir}/uke-control-pogo-integration/packaging/check-pogo-integration.sh %{_builddir}/uke-control-pogo-integration %{buildroot} %{_builddir}/ukectl/target/release/uke-pogo-desktop
cd %{_builddir}/ukectl
cargo test --offline --target-dir target --lib pogo_auth:: -- --nocapture
status=0
%{buildroot}/usr/libexec/uke-pogo-auth > pogo-auth-usage.txt 2>&1 || status=$?
test "$status" -eq 1
grep -Fx 'uke-pogo-auth: Usage: uke-pogo-auth --check [KERNEL_RELEASE] | --serve | --once | --bridge-attached' pogo-auth-usage.txt
readelf -d %{buildroot}/usr/libexec/uke-pogo-auth > installed-pogo-auth-linkage.txt
! grep -Eq '\((RPATH|RUNPATH)\)|libstdc\+\+' installed-pogo-auth-linkage.txt
printf 'Rust Pogo authentication fixtures, admission and exact Fedora linkage passed\n'
)
(
cd %{_builddir}/ukectl
%{__cc} %{build_cflags} -std=gnu17 -UNDEBUG -Wall -Wextra -Werror \
    tests/pogo-desktop-bus-fixture.c %{build_ldflags} $(pkg-config --cflags --libs libsystemd) -o pogo-desktop-fixture
cargo test --offline --target-dir target --lib pogo_desktop:: -- --nocapture
UKE_POGO_DESKTOP_FIXTURE="$PWD/pogo-desktop-fixture" timeout 25s dbus-run-session -- \
    cargo test --offline --target-dir target --lib private_bus_checks_native_paths_and_restarts_only_the_existing_unit -- --ignored --nocapture
printf 'Rust pogo desktop fixtures and installed linkage passed\n'
)

bash %{_builddir}/uke-control-fastrpc-provider/tests/ssc-cache-postun.sh %{_specdir}/uke-control.spec
bash %{_builddir}/uke-control-fastrpc-provider/packaging/check-fastrpc-provider.sh %{_builddir}/uke-control-fastrpc-provider %{_builddir}/uke-control-ssc-overlay %{buildroot}
(
cd %{_builddir}/ukectl
cargo test --offline --target-dir target --bin uke-ssc-cache -- --nocapture
readelf -h %{buildroot}%{_libexecdir}/uke-ssc-cache | grep -E 'Machine:.*AArch64'
readelf -d %{buildroot}%{_libexecdir}/uke-ssc-cache > ssc-cache-linkage.txt
if grep -F 'libstdc++' ssc-cache-linkage.txt; then exit 1; fi
printf 'Rust FastRPC sensor cache fixtures and installed linkage passed\n'
)
(
ssc=%{_builddir}/uke-control-ssc-overlay
cd "$ssc/legacy"
mkdir contract
for name in hexagonfs hexagonfs_mapped hexagonfs_virt_dir rpcd_builder;do
 gcc -std=gnu11 -O2 -Wall -Wextra -Werror -Wno-unused-parameter -I include \
 -c hexagonrpcd/$name.c -o contract/$name.o
done
g++ -std=c++20 -O2 -Wall -Wextra -Werror -I hexagonrpcd "$ssc/inputs/hexagon-registry.cpp" contract/*.o -o contract/registry
./contract/registry
sed -n '/^static int create_shell_pd(/,/^}/p' hexagonrpcd/rpcd.c > contract/shell-function.h
gcc -std=gnu11 -O2 -Wall -Wextra -Werror -I contract "$ssc/inputs/hexagon-shell.c" -o contract/shell
./contract/shell
sed -n '/^static void \*start_reverse_tunnel(/,/^}/p' hexagonrpcd/rpcd.c > contract/listener-function.h
gcc -std=gnu11 -O2 -Wall -Wextra -Werror -I contract "$ssc/inputs/hexagon-readiness.c" -o contract/readiness
./contract/readiness
mkdir -p src tests
cp "$ssc/inputs/ssc-cache.cpp" src/ssc-cache.cpp
cp "$ssc/inputs/ssc-cache-test.cpp" tests/ssc-cache.cpp
g++ -std=c++20 -O2 -Wall -Wextra -Werror tests/ssc-cache.cpp -o contract/cache
mkdir contract/cache-fixture
./contract/cache "$PWD/contract/cache-fixture"
)
echo bb89e19940438986689f18308148743bcf45ed4ead700be62b06ce0043756394 "%{SOURCE150}" | sha256sum -c --strict
bash %{_builddir}/uke-control-ssc-overlay/ssc-unit-state-test.sh "%{SOURCE150}"
bash %{_builddir}/uke-control-ssc-overlay/ssc-refresh-test.sh %{_specdir}/uke-control.spec
(
cd %{_builddir}/uke-control-ssc-overlay/qualified
test ! -e /etc/senemos/kernel-update.conf
reference=%{_builddir}/uke-fastrpc-fedora-reference
export LD_LIBRARY_PATH="$reference/root%{_libdir}"
test "$(rpm -qp --dbpath "$reference/trust" --qf '%%{VERSION}-%%{RELEASE}' %{SOURCE123})" = 1.0.8-1.fc46
test "$(rpm -qp --dbpath "$reference/trust" --qf '%%{SHA256HEADER}' %{SOURCE123})" = "$(jq -er .fedora.rpm_header_sha256 fastrpc-notify.json)"
printf '%%s  %%s\n' "$(jq -er .fedora.listener_elf_sha256 fastrpc-notify.json)" "$reference/root%{_libdir}/libadsp_default_listener.so.1.0.0" | sha256sum -c --strict --quiet -
(cd "$reference/root"; sha256sum -c --strict --quiet "$reference/extracted.sha256")
readelf -h libuke-fastrpc-notify.so | grep -q AArch64
readelf -d "$reference/root%{_libdir}/libadsp_default_listener.so.1.0.0" > original.dynamic
! grep -q SYMBOLIC original.dynamic
objdump -d "$reference/root%{_libdir}/libadsp_default_listener.so.1.0.0" > original.disassembly
grep -Eq 'bl[[:space:]]+[0-9a-f]+ <adsp_default_listener_register@plt>' original.disassembly
grep -Eq 'bl[[:space:]]+[0-9a-f]+ <adsp_default_listener1_register@plt>' original.disassembly
bash fastrpc-notify-test.sh "$PWD/fixture" "$PWD/libuke-fastrpc-notify.so"
printf '%%s  %%s\n' "$(jq -er .fedora.library_elf_sha256 files/fastrpc-files.json)" "$reference/root%{_libdir}/libadsprpc.so.1.0.0" | sha256sum -c --strict --quiet -
mkdir files-fixture-root
timeout 15 ./files-fixture "$PWD/files-fixture-root"
test ! -e files-fixture-root
./session-abi
bash session/fastrpc-session-test.sh "$PWD/session-fixture" "$PWD/session-worker" "$PWD/libuke-fastrpc-notify.so" "$PWD/session-mocks.so"
for binary in %{buildroot}/usr/libexec/uke-control/fastrpc-session %{buildroot}/usr/lib64/uke-control/libuke-fastrpc-notify.so; do
    readelf -h "$binary" | grep -F AArch64
    readelf -d "$binary" > runtime-fastrpc-linkage.txt
    ! grep -F 'libstdc++' runtime-fastrpc-linkage.txt
done
nm -D --defined-only %{buildroot}/usr/lib64/uke-control/libuke-fastrpc-notify.so | awk '{print $3}' | LC_ALL=C sort > fastrpc-adapter-exports
printf '%%s\n' adsp_default_listener1_register adsp_default_listener_register > fastrpc-expected-exports
cmp fastrpc-adapter-exports fastrpc-expected-exports
printf 'Native FastRPC session and notification use the exact original listener ABI on ARM64\n'
(cd "$reference/root"; sha256sum -c --strict --quiet "$reference/extracted.sha256")
)
adaptive=%{_builddir}/uke-control-adaptive/runtime
ctest --test-dir "$adaptive/redhat-linux-build" --output-on-failure --force-new-ctest-process -j"$RPM_BUILD_NCPUS"
ctest --test-dir %{_builddir}/uke-control-adaptive/adreno-rust/build --output-on-failure -j"$RPM_BUILD_NCPUS"
test ! -e %{buildroot}%{_libdir}/qt6/plugins/ksystemstats/libuke_adreno_fixture.so
printf 'Rust Adreno plugin passed its KDE factory and sensor tests\n'
for item in 71-uke-tablet-mode.rules 61-uke-display-ddc.rules 60-block-scheduler.rules;do udevadm verify "$adaptive/packaging/$item";done
(cd "$adaptive";sh tests/ddc-config.sh)
(
cd "$adaptive"
test "$(grep -c '^run_helper() ' tests/ddc-config.sh)" = 1
sed '/^run_helper() /c\run_helper() { "$UKE_DDC_CONFIG" "$sysfs"; }' tests/ddc-config.sh > installed-ddc-contract.sh
UKE_DDC_CONFIG=%{buildroot}/usr/libexec/senemos-uke/uke-ddc-config sh installed-ddc-contract.sh
cd %{_builddir}/ukectl
cargo test --offline --target-dir target --bin uke-ddc-config -- --nocapture
readelf -h %{buildroot}/usr/libexec/senemos-uke/uke-ddc-config | grep -E 'Machine:.*AArch64'
readelf -d %{buildroot}/usr/libexec/senemos-uke/uke-ddc-config > ddc-config-linkage.txt
if grep -F 'libstdc++' ddc-config-linkage.txt; then exit 1; fi
printf 'Rust DDC binary passed the unchanged topology and precedence assertions\n'
)
systemd-tmpfiles --dry-run --create "$adaptive/packaging/uke-suspend.conf"
bash %{_builddir}/uke-control-adaptive-overlay/adaptive-unit-state-test.sh "%{SOURCE150}"
adreno=%{_builddir}/uke-control-adaptive/adreno-rust
bash "%{SOURCE152}" %{buildroot}%{_libdir}/qt6/plugins/ksystemstats/libuke_adreno.so > "$adreno/installed-plugin.requires"
cmp "$adreno/generated-plugin.requires" "$adreno/installed-plugin.requires"
printf "Adreno plugin runtime dependencies follow the final build and remain conditional on KSystemStats.\n"
printf 'Adaptive17 native plugin,parser,DDC,udev,tmpfiles and transaction checks retained;no physical display acceptance implied.\n'
make -C %{_builddir}/uke-control-battery/runtime CXX="%{__cxx}" CXXFLAGS="%{build_cxxflags}" LDFLAGS="%{build_ldflags}" validate test-native
bash %{_builddir}/uke-control-battery/overlay/battery-unit-state-test.sh "%{SOURCE150}"
printf 'Battery/offline original native checks retained; no physical charger-boot acceptance implied.\n'
bash %{_builddir}/uke-control-charge-wait/check-charge-wait-native.sh %{_builddir}/uke-control-charge/runtime
printf 'Control charge wait: actual helper,same protection interval and retained runtime/config ownership; physical power acceptance remains open.\n'
bash %{_builddir}/uke-control-charge/tests/charge-unit-state.sh "%{SOURCE150}"
%{_builddir}/uke-control-charge/runtime/build/uke-charge-control --help | grep -F apply-cap80-online
printf 'Control charge ownership: native91 source delta,helper and retained unit/config payload; no electrical or event-monitor parity claim.\n'
udevadm verify --resolve-names=never %{SOURCE42}
cmp %{SOURCE42} %{buildroot}/usr/lib/udev/rules.d/89-uke-native-proximity.rules
cmp %{SOURCE43} %{buildroot}%{_docdir}/uke-control/NATIVE-PROXIMITY-SELECTION.md
printf 'Control native proximity selection: versioned event-discovery rule and existing216 cohort retained; no new service or physical acceptance.\n'
udevadm verify --resolve-names=never %{_builddir}/uke-control-nfc/nfc/70-uke-nfc-ir.rules
bash %{_builddir}/uke-control-nfc/nfc/tests/session-acl.sh
bash %{_builddir}/uke-control-nfc/nfc/tests/check.sh
printf '%%s  %%s\n' "$(jq -er .sha256 %{_builddir}/uke-control-nfc/nfc/uapi-source.json)" %{_builddir}/uke-control-nfc/nfc/include/fm19511.h | sha256sum -c --strict --quiet -
readelf -h %{buildroot}%{_bindir}/uke-nfc-tag | grep -E 'Machine:.*(AArch64|X86-64)'
%{buildroot}%{_bindir}/uke-nfc-tag --help
set +e
%{buildroot}%{_bindir}/uke-nfc-tag read 0xffff 2 > nfc-invalid.stdout 2> nfc-invalid.stderr
nfc_status=$?
set -e
test "$nfc_status" = 2
test ! -s nfc-invalid.stdout
grep -F 'without address wrap' nfc-invalid.stderr
cmp %{_builddir}/uke-control-nfc/nfc/70-uke-nfc-ir.rules %{buildroot}/usr/lib/udev/rules.d/70-uke-nfc-ir.rules
for compiler in g++ clang++;do
 CXX=$compiler bash %{_builddir}/uke-control-speaker/tests/audio-speaker-runtime-contract.sh
 CXX=$compiler bash %{_builddir}/uke-control-speaker/tests/audio-speaker-service-contract.sh
done
bash %{_builddir}/uke-control-speaker/tests/audio-speaker-preflight-contract.sh
bash %{_builddir}/uke-control-speaker-overlay/tests/speaker-state.sh "%{SOURCE151}"
bash %{_builddir}/uke-control-session/tests/session/speaker-orientation.sh
test -x %{buildroot}/usr/libexec/uke-speaker-orientation
(
cd %{_builddir}/ukectl
cargo test --offline --target-dir target --lib speaker_orientation:: -- --nocapture
cargo test --offline --target-dir target --lib uses_pid_then_explicit_session_before_discovering_a_unique_session -- --nocapture
readelf -h %{buildroot}%{_libexecdir}/uke-speaker-orientation | grep -E 'Machine:.*AArch64'
readelf -d %{buildroot}%{_libexecdir}/uke-speaker-orientation > speaker-orientation-linkage.txt
grep -F 'libasound.so.2' speaker-orientation-linkage.txt
if grep -E 'libstdc\+\+|libQt6' speaker-orientation-linkage.txt; then exit 1; fi
cmp %{_builddir}/uke-control-session/packaging/uke-speaker-orientation.desktop %{buildroot}/etc/xdg/autostart/uke-speaker-orientation.desktop
if test -e /dev/snd || test -e /etc/uke-speaker-orientation-zero; then exit 1; fi
%{__cc} %{build_cflags} -std=gnu17 -UNDEBUG -Wall -Wextra -Werror -fPIC -shared \
    tests/speaker-orientation-abi-fixture.c %{build_ldflags} $(pkg-config --cflags --libs alsa libsystemd) -o speaker-abi-fixture.so
%{__cc} %{build_cflags} -std=gnu17 -UNDEBUG -Wall -Wextra -Werror \
    tests/speaker-orientation-wayland-fixture.c %{build_ldflags} $(pkg-config --cflags --libs wayland-server) -o speaker-wayland-fixture
runtime=$(mktemp -d /tmp/uke-spk.XXXXXXXX)
XDG_RUNTIME_DIR="$runtime" timeout --kill-after=2s 15s ./speaker-wayland-fixture \
    %{buildroot}%{_libexecdir}/uke-speaker-orientation "$PWD/speaker-abi-fixture.so" "$runtime/active" "$runtime/trace"
printf 'Rust speaker orientation fixtures and installed linkage passed\n'
)
(
cd %{_builddir}/ukectl
cargo test --offline --target-dir target --lib install_profile:: -- --nocapture
for witness in btrfs rtc; do
    %{__cc} %{build_cflags} -std=gnu17 -Wall -Wextra -Werror "tests/install-profile-$witness-abi.c" %{build_ldflags} -o "install-profile-$witness-abi"
    "./install-profile-$witness-abi"
done
helper=%{buildroot}%{_libexecdir}/senemos-uke/uke-install-profile
readelf -h "$helper" | grep -E 'Machine:.*AArch64'
readelf -d "$helper" > install-profile-linkage.txt
if grep -Fq 'libstdc++.so' install-profile-linkage.txt; then exit 1; fi
status=0
"$helper" > install-profile-usage.txt 2>&1 || status=$?
test "$status" -eq 1
grep -Fx 'uke-install-profile: Usage: uke-install-profile initialize|reconcile|status|check|grow|clock-save|clock-save-required|clock-restore|clock-counter-check|rtc-sync|rtc-check' install-profile-usage.txt
printf 'Rust install profile guards and installed linkage passed\n'
)
(
cd %{_builddir}/ukectl
cargo test --offline --target-dir target --lib battery_collector:: -- --nocapture
cargo test --offline --target-dir target --lib battery_model:: -- --nocapture
binary=%{buildroot}%{_bindir}/uke-battery
readelf -h "$binary" | grep -E 'Machine:.*AArch64'
readelf -d "$binary" > battery-observer-linkage.txt
if grep -Fq 'libstdc++.so' battery-observer-linkage.txt; then exit 1; fi
fixture=%{_builddir}/uke-control-battery/runtime/tests/battery-collector.sh
test "$(grep -c '^make .*uke-battery"$' "$fixture")" -eq 1
sed '/^make .*uke-battery"$/c mkdir -p "$work/build"\nln -s -- "$UKE_BATTERY_FIXTURE_BINARY" "$work/build/uke-battery"' \
    "$fixture" > "${fixture%.sh}-rust.sh"
UKE_BATTERY_FIXTURE_BINARY="$binary" bash "${fixture%.sh}-rust.sh"
timeout --kill-after=2s 30s dbus-run-session -- bash tests/battery-observer-private-bus.sh "$binary"
printf 'Rust battery observer fixtures and installed linkage passed\n'
)
(
cd %{_builddir}/ukectl
cargo test --offline --target-dir target --lib offline_ -- --nocapture
cargo test --offline --target-dir target --lib drm::offline:: -- --nocapture
cargo test --offline --target-dir target --lib plymouth:: -- --nocapture
cargo test --offline --target-dir target --bin offline-target-generator -- --nocapture
%{__cc} %{build_cflags} -std=gnu17 -Wall -Wextra -Werror $(pkg-config --cflags libdrm) tests/offline-charge-abi.c %{build_ldflags} -o offline-charge-abi
./offline-charge-abi
binary=%{buildroot}%{_libexecdir}/uke-offline-charge
readelf -h "$binary" | grep -E 'Machine:.*AArch64'
readelf -d "$binary" > offline-charge-linkage.txt
grep -F libdrm.so offline-charge-linkage.txt
if grep -Fq 'libstdc++.so' offline-charge-linkage.txt; then exit 1; fi
"$binary" --status | jq -e '.kind == "uke_offline_charge_boot" and (.firmware_set_performed | not)'
printf 'Rust offline charge fixtures and installed linkage passed\n'
)
(
cd %{_builddir}/ukectl
speaker=tools/speaker-runtime
speaker_reference=%{_builddir}/uke-control-speaker
cargo test --offline --target-dir target/speaker-runtime --manifest-path "$speaker/Cargo.toml" --lib -- --nocapture
%{__cc} %{build_cflags} -std=gnu11 -Wall -Wextra -Werror $(pkg-config --cflags alsa) -fsyntax-only "$speaker/tests/asound-abi.c"
%{__cxx} %{build_cxxflags} -std=c++20 -Wall -Wextra -Werror "$speaker_reference/src/audio/uke-speaker-runtime.cpp" \
    %{build_ldflags} $(pkg-config --cflags --libs alsa libcrypto) -o speaker-cli-reference
%{__cxx} %{build_cxxflags} -std=c++20 -Wall -Wextra -Werror -fPIC -shared "$speaker_reference/tests/audio-speaker-control-mock.cpp" \
    $(pkg-config --cflags --libs alsa) -o speaker-alsa-fixture.so
binary=%{buildroot}/usr/bin/uke-speaker-runtime
readelf -h "$binary" | grep -E 'Machine:.*AArch64'
readelf -d "$binary" > speaker-runtime-linkage.txt
if grep -Fq 'libstdc++.so' speaker-runtime-linkage.txt; then exit 1; fi
bash "$speaker/tests/command-parity.sh" ./speaker-cli-reference "$binary" "$PWD/speaker-alsa-fixture.so"
cargo test --offline --target-dir target --lib speaker_preflight:: -- --nocapture
%{buildroot}/usr/bin/uke-speaker-gain-preflight --help > speaker-preflight-native.help
bash "$speaker_reference/src/audio/speaker-gain-preflight.sh" --help > speaker-preflight-reference.help
cmp speaker-preflight-native.help speaker-preflight-reference.help
for binary in %{buildroot}/usr/bin/uke-speaker-gain-preflight %{buildroot}/usr/libexec/uke-speaker-prepare-data; do
    readelf -h "$binary" | grep -F AArch64
    readelf -d "$binary" > speaker-helper-linkage.txt
    ! grep -F 'libstdc++' speaker-helper-linkage.txt
done
printf 'Native speaker preflight and generic data cache fixtures passed on ARM64\n'
)
(
cd %{_builddir}/ukectl
charge_reference=%{_builddir}/uke-control-charge/runtime
make -C %{_builddir}/uke-control-charge/runtime CXX="%{__cxx}" CXXFLAGS="%{build_cxxflags}" LDFLAGS="%{build_ldflags}" %{_builddir}/uke-control-charge/runtime/build/uke-charge-control
readelf -h %{_builddir}/uke-control-charge/runtime/build/uke-charge-control | grep -F AArch64
%{__cxx} %{build_cxxflags} -std=c++20 -UNDEBUG -Wall -Wextra -Werror -I"$charge_reference/src/battery" \
    tests/charge-profile-reference.cpp "$charge_reference/src/battery/control-profile.cpp" "$charge_reference/src/battery/record.cpp" \
    %{build_ldflags} $(pkg-config --cflags --libs libsystemd libcrypto) -o charge-profile-reference
UKE_CHARGE_PROFILE_REFERENCE="$PWD/charge-profile-reference" cargo test --offline --target-dir target --lib charge_backend:: -- --nocapture
cargo test --offline --target-dir target --lib battery_pd_contract:: -- --nocapture
binary=%{buildroot}%{_libexecdir}/uke-charge-control
readelf -h "$binary" | grep -E 'Machine:.*AArch64'
readelf -d "$binary" > charge-control-linkage.txt
if grep -Fq 'libstdc++.so' charge-control-linkage.txt; then exit 1; fi
bash tests/charge-control-command-parity.sh "$charge_reference/build/uke-charge-control" "$binary"
)
mapfile -t rollback_sources < <(find %{_builddir}/uke-control-2.8.1/work -type f -path '*/tests/rollback.cpp')
test ${#rollback_sources[@]} = 1
g++ -std=c++20 -O2 -UNDEBUG -Wall -Wextra -Werror "${rollback_sources[0]}" -o %{_builddir}/rollback-cli-contract
%{_builddir}/rollback-cli-contract
(
cd "%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1"
(
cd "%{_builddir}/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1"
ulimit -c 0
/usr/bin/make -O -j${RPM_BUILD_NCPUS} V=1 VERBOSE=1 check


)

)
contract=%{_builddir}/uke-control-frontend-contract
export LD_LIBRARY_PATH=$(cat "$contract/library-directory")${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}
"$contract/frontend-request" --help > /dev/null
set +e
"$contract/frontend-request" status > "$contract/captured-read-refusal" 2>&1
status=$?
set -e
test $status = 64
grep -F 'read-only query interface' "$contract/captured-read-refusal"
frontend=%{buildroot}%{_libexecdir}/uke-control/frontend-request
readelf -h "$frontend" | grep -F AArch64
if readelf -d "$frontend" | grep -Eq 'libuke-control|libstdc[+][+]'; then exit 1; fi
cmp <("$contract/frontend-request" --help) <("$frontend" --help)
frontend_status=0
"$frontend" status > "$contract/native-captured-read-refusal" 2>&1 || frontend_status=$?
test "$frontend_status" = 64
cmp "$contract/captured-read-refusal" "$contract/native-captured-read-refusal"

mapfile -t seamless_sources < <(find %{_builddir} -type f -path '*/tests/seamless-policy.cpp')
test ${#seamless_sources[@]} = 1
g++ -std=c++20 -O2 -UNDEBUG -Wall -Wextra -Werror -Wno-unused-function "${seamless_sources[0]}" -o %{_builddir}/seamless-policy-contract $(pkg-config --cflags --libs fdisk zlib openssl libsystemd)
%{_builddir}/seamless-policy-contract
mapfile -t policy_sources < <(find %{_builddir} -type f -path '*/tests/rollback-policy.cpp')
test ${#policy_sources[@]} = 1
g++ -std=c++20 -O2 -UNDEBUG -Wall -Wextra -Werror -Wno-unused-function "${policy_sources[0]}" -o %{_builddir}/rollback-policy-contract $(pkg-config --cflags --libs fdisk zlib openssl libsystemd)
%{_builddir}/rollback-policy-contract
(
cd "%{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102"
test -f %{buildroot}/usr/lib/clock-epoch
test $(stat -c %Y %{buildroot}/usr/lib/clock-epoch) -eq $(stat -c %Y src/profiles/clock-epoch)
bash tests/oem-video.sh
udevadm verify src/udev/72-uke-system-heap.rules
cmp src/profiles/60-uke-security.conf %{buildroot}/usr/lib/sysctl.d/60-uke-security.conf
bash tests/shutdown-trace.sh
bash tests/ppd-home.sh
bash tests/installation-policy.sh
bash tests/slot-control.sh
bash tests/alternating-prewrite.sh
bash tests/rollback-off-crc.sh
bash tests/crc-snapshot-identity.sh
bash tests/userdata-update.sh
bash %{SOURCE134} src/kernel-update.cpp
bash tests/development-trial.sh
g++ -std=c++20 -O2 -Wall -Wextra -Werror tests/touch-health.cpp -o touch-health-contract
./touch-health-contract
g++ -std=c++20 -O1 -g -UNDEBUG -Wall -Wextra -Werror -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer tests/touch-health.cpp -o touch-health-sanitized
ASAN_OPTIONS=detect_leaks=1:abort_on_error=1 UBSAN_OPTIONS=halt_on_error=1 ./touch-health-sanitized
g++ -std=c++17 -O2 -Wall -Wextra -Werror tests/usb-port.cpp -o usb-port-contract
./usb-port-contract
bash tests/usb-inventory.sh
bash tests/usb-auto.sh
bash tests/usb-ownership.sh
g++ -std=c++17 -Wall -Wextra -Werror -O2 tests/wifi-factory.cpp -o wifi-factory-contract
./wifi-factory-contract
g++ -std=c++20 -O2 -Wall -Wextra -Werror -Wno-unused-function tests/bluetooth-address.cpp -o bluetooth-address-contract
./bluetooth-address-contract
(
cd %{_builddir}/ukectl
cargo test --offline --target-dir target --bin uke-bluetooth-address --bin uke-wifi-factory -- --nocapture
for file in %{buildroot}%{_libexecdir}/uke-bluetooth-address %{buildroot}%{_libexecdir}/senemos-uke/uke-wifi-factory; do
    readelf -h "$file" | grep -E 'Machine:.*AArch64'
    readelf -d "$file" > wireless-factory-linkage.txt
    if grep -F 'libstdc++' wireless-factory-linkage.txt; then exit 1; fi
done
printf 'Rust wireless factory helpers and installed linkage passed\n'
)
bash tests/startup-contract.sh
bash tests/startup-native.sh
g++ -std=c++20 -O2 -Wall -Wextra -Werror tests/kernel-update.cpp -o kernel-update-contract $(pkg-config --cflags --libs fdisk zlib openssl libsystemd)
./kernel-update-contract | tee merged-kernel-layout-results.txt
grep -Fx 'Merged kernel ownership: exact ABI, uniform layout and preserved rollback checks passed' merged-kernel-layout-results.txt
g++ -std=c++20 -O2 -Wall -Wextra -Werror tests/slot-selection.cpp -o slot-selection-contract
./slot-selection-contract
g++ -std=c++20 -O2 -Wall -Wextra -Werror tests/rtc-clock.cpp -o rtc-clock-contract
./rtc-clock-contract
bash tests/rtc-packaging.sh
g++ -std=c++20 -O2 -Wall -Wextra -Werror tests/trial-health.cpp -o trial-health-contract
./trial-health-contract
bash tests/automatic-policy-rpm.sh "$PWD/kernel-update-contract"
g++ -std=c++17 -O2 -Wall -Wextra -Werror -pthread tests/native-profile-ready.cpp -o native-profile-ready-contract $(pkg-config --cflags --libs libsystemd)
bash tests/native-profile-ready.sh ./native-profile-ready-contract
(
cd %{_builddir}/ukectl
%{__cc} %{build_cflags} -std=gnu17 -UNDEBUG -Wall -Wextra -Werror tests/power-profile-ready-fixture.c %{build_ldflags} $(pkg-config --cflags --libs libsystemd) -o profile-fixture
UKE_PROFILE_FIXTURE="$PWD/profile-fixture" timeout 25s dbus-run-session -- cargo test --offline --target-dir target --lib profile_refresh_preserves_unit_admission_and_error_semantics -- --ignored --nocapture
readelf -h %{buildroot}/usr/libexec/senemos-uke/uke-native-power-profile-ready | grep -E 'Machine:.*AArch64'
readelf -d %{buildroot}/usr/libexec/senemos-uke/uke-native-power-profile-ready > power-profile-linkage.txt
if grep -F 'libstdc++' power-profile-linkage.txt; then exit 1; fi
)
g++ -std=c++17 -O2 -Wall -Wextra -Werror tests/native-profile-udev.cpp -o native-profile-udev-contract $(pkg-config --cflags --libs umockdev-1.0)
timeout --signal=KILL 25 umockdev-wrapper ./native-profile-udev-contract "$PWD/tests/native-profile-udev.sh"
g++ -std=c++20 -O2 -Wall -Wextra -Werror tests/touch-launcher.cpp -o touch-launcher-contract
./touch-launcher-contract
(
cd %{_builddir}/ukectl
cargo test --offline --target-dir target --bin uke-touchscreen -- --nocapture
readelf -h %{buildroot}%{_libexecdir}/senemos-uke/uke-touchscreen | grep -E 'Machine:.*AArch64'
readelf -d %{buildroot}%{_libexecdir}/senemos-uke/uke-touchscreen > touch-selector-rust-linkage.txt
if grep -F libstdc++ touch-selector-rust-linkage.txt; then exit 1; fi
printf 'Rust touchscreen selector fixtures and installed linkage passed\n'
)
g++ -std=c++20 -O2 -Wall -Wextra -Werror touch-runtime/legacy/tests/touch-input.cpp touch-runtime/legacy/src/upstream/nt36532-thp/nvt_touch_core.cpp -lcrypto -lsystemd -o touch-input-contract
./touch-input-contract
g++ -std=c++20 -O2 -Wall -Wextra -Werror touch-runtime/legacy/tests/touch-normal-probe.cpp -lcrypto -o touch-normal-contract
./touch-normal-contract
g++ -std=c++20 -O2 -Wall -Wextra -Werror touch-runtime/legacy/tests/touch-assignment.cpp -o touch-assignment-contract
timeout 15 bash -c 'ulimit -v 262144; exec ./touch-assignment-contract'
(
reference="$PWD/touch-runtime/legacy/src/upstream/nt36532-thp"
cd %{_builddir}/uke-touch-thp
(cd "$reference"; sha256sum --check --strict --quiet <<'UKE_TOUCH_REFERENCE'
7619b12a440be1f64cacb47b4b617fcfcf4486853822323f8d143c6e73aba9b1  nvt_touch_core.cpp
473a2b7b71cea8f7143706ac563c6c9b81be1b31e51d841dec37a404c2c1ee94  nvt_touch_core.hpp
UKE_TOUCH_REFERENCE
)
gcc -std=c11 -O2 -Wall -Wextra -Werror reference/linux-layout.c -o linux-layout
./linux-layout
cargo test --offline --release --lib -- --test-threads=1
g++ -std=c++20 -O2 -Wall -Wextra -Werror -I"$reference" tests/reference-frames.cpp "$reference/nvt_touch_core.cpp" -o nvt-reference
UKE_THP_REFERENCE="$PWD/nvt-reference" cargo test --offline --release --test reference_frames -- --ignored
binary=%{buildroot}/usr/libexec/senemos-uke/uke-touch-thp
result=0
"$binary" --invalid-route > cli.out 2>&1 || result=$?
test "$result" -eq 1
grep -Fx 'Usage: uke-touch-thp --daemon | --live-lab | --probe-game-rates' cli.out
readelf -h "$binary" | grep -F AArch64
readelf -d "$binary" > thp-linkage.txt
! grep -F libstdc++ thp-linkage.txt
printf 'Rust NT36532 runtime matched the original slot and coordinate fixture on ARM64\n'
)

)
bash %{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/tests/rtc-counter-offset.sh
bash %{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/tests/o82-private-color.sh
bash %{_builddir}/uke-boot-integration-1.8.102/work/uke-boot-integration/uke-boot-integration-1.8.102/tests/managed-firmware.sh

(
mkdir -p '%{_builddir}/uke-control-2.8.1/o82-build/'
cd '%{_builddir}/uke-control-2.8.1/o82-build/'
gcc -std=c11 -Wall -Wextra -Werror -x c -fsyntax-only o82-regdma.h
gcc -std=c11 -Wall -Wextra -Werror -x c -fsyntax-only o82-color-firmware.h
gcc -std=c11 -Wall -Wextra -Werror -x c -fsyntax-only o82-sixzone-format.h
gcc -std=c11 -Wall -Wextra -Werror -x c -fsyntax-only o82-hsic-format.h
./uke-o82-color-profile --self-test
native_o82=%{buildroot}%{_bindir}/uke-o82-color-profile
readelf -h "$native_o82" | grep -F AArch64
readelf -d "$native_o82" > native-o82.linkage
grep -F "[liblcms2.so.2]" native-o82.linkage
! grep -F libstdc++ native-o82.linkage
"$native_o82" --self-test
clang++ -std=c++20 -O1 -g -UNDEBUG -Wall -Wextra -Werror \
    -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer \
    o82-color-profile.cpp $(pkg-config --cflags --libs json-c lcms2 openssl) \
    -o color-profile-sanitized
./color-profile-sanitized --self-test
g++ -std=c++20 -O2 -UNDEBUG -Wall -Wextra -Werror -I. \
    -Wl,--wrap=main o82-stock-profile-contract.cpp $(pkg-config --cflags --libs json-c lcms2 openssl) -o stock-profile-contract
./stock-profile-contract
clang++ -std=c++20 -O1 -g -UNDEBUG -Wall -Wextra -Werror -I. \
    -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer \
    -Wl,--wrap=main o82-stock-profile-contract.cpp $(pkg-config --cflags --libs json-c lcms2 openssl) -o stock-profile-sanitized
./stock-profile-sanitized
g++ -std=c++20 -O2 -UNDEBUG -Wall -Wextra -Werror -I. \
    o82-hdr-edid-contract.cpp $(pkg-config --cflags --libs libdisplay-info) -o edid-contract
./edid-contract
bash tests/o82-profile-loader-contract.sh .
bash tests/o82-memory-payload-contract.sh .
g++ -std=c++20 -O2 -UNDEBUG -Wall -Wextra -Werror -I. \
    -Wl,--wrap=main o82-hsic-payload-contract.cpp $(pkg-config --cflags --libs json-c lcms2 openssl) -o hsic-payload
./hsic-payload
clang++ -std=c++20 -O1 -g -UNDEBUG -Wall -Wextra -Werror -I. \
    -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer \
    -Wl,--wrap=main o82-hsic-payload-contract.cpp $(pkg-config --cflags --libs json-c lcms2 openssl) -o hsic-payload-sanitized
./hsic-payload-sanitized
g++ -std=c++20 -O2 -UNDEBUG -Wall -Wextra -Werror -I. o82-hsic-contract.cpp -o hsic-converter
./hsic-converter
clang++ -std=c++20 -O1 -g -UNDEBUG -Wall -Wextra -Werror -I. \
    -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer \
    o82-hsic-contract.cpp -o hsic-converter-sanitized
./hsic-converter-sanitized

g++ -std=c++20 -O2 -UNDEBUG -Wall -Wextra -Werror -I. \
    -Wl,--wrap=main o82-sixzone-payload-contract.cpp $(pkg-config --cflags --libs json-c lcms2 openssl) -o sixzone-payload
./sixzone-payload
clang++ -std=c++20 -O1 -g -UNDEBUG -Wall -Wextra -Werror -I. \
    -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer \
    -Wl,--wrap=main o82-sixzone-payload-contract.cpp $(pkg-config --cflags --libs json-c lcms2 openssl) -o sixzone-payload-sanitized
./sixzone-payload-sanitized
g++ -std=c++20 -O2 -UNDEBUG -Wall -Wextra -Werror -I. \
    o82-sixzone-contract.cpp -o sixzone-converter
./sixzone-converter
g++ -std=c++20 -O2 -UNDEBUG -Wall -Wextra -Werror -I. \
    -Wl,--wrap=main o82-gamut-grid-contract.cpp $(pkg-config --cflags --libs json-c lcms2 openssl) -o gamut-grid
./gamut-grid
clang++ -std=c++20 -O1 -g -UNDEBUG -Wall -Wextra -Werror -I. \
    -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer \
    -Wl,--wrap=main o82-gamut-grid-contract.cpp $(pkg-config --cflags --libs json-c lcms2 openssl) -o gamut-grid-sanitized
./gamut-grid-sanitized
g++ -std=c++20 -O2 -UNDEBUG -Wall -Wextra -Werror -I. \
    -DO82_COLOR_IMPLEMENTATION='"o82-color-before-grid.cpp"' \
    -Wl,--wrap=main o82-gamut-grid-contract.cpp $(pkg-config --cflags --libs json-c lcms2 openssl) -o gamut-grid-before
set +e
./gamut-grid-before > gamut-grid-before.log 2>&1
before_status=$?
set -e
test "$before_status" = 1
grep -E '^OEM gamut grid regression rejected: [1-9][0-9]*/[0-9]+ checks failed$' gamut-grid-before.log

)

bash %{SOURCE15} %{SOURCE16}
for compiler in g++ clang++;do
 $compiler -std=c++20 -O2 -UNDEBUG -Wall -Wextra -Werror -I%{_sourcedir} %{SOURCE20} -o unstable-release-test
 ./unstable-release-test
done

%post -n uke-control
%systemd_post uke-face-unlock.socket
%tmpfiles_create uke-face-unlock.conf
# UKE_SETUP_CDC23_POST_BEGIN
%systemd_post uke-control-setup-cdc.service uke-control-setup-console.service uke-control-setup-cdc-finish.service uke-control-setup-cdc-finish.path
# UKE_SETUP_CDC23_POST_END
%systemd_post uke-pogo-auth.service
%systemd_user_post uke-pogo-desktop.service
%udev_rules_update
# Coldplug supplies already present when the package installs their systemd aliases.
/usr/libexec/uke-control/rpm-unit-migration coldplug power-supplies || :
%systemd_post uke-ssc-cache.service uke-ssc-root.service uke-ssc-sensors.service
%systemd_post uke-adaptive-display.target
command -v systemd-tmpfiles >/dev/null && systemd-tmpfiles --create /usr/lib/tmpfiles.d/uke-suspend.conf || :
%systemd_post uke-battery.service
%systemd_post uke-charge-control.service uke-charge-automatic.service uke-charge-protection.service uke-charge-night.service uke-mi-fc2.service
(
:
/usr/bin/systemd-sysusers /usr/lib/sysusers.d/uke-control-rgb.conf || exit 1
/usr/bin/semodule -i /usr/share/selinux/packages/uke_control_rgb.pp || exit 1
/usr/bin/restorecon /usr/libexec/uke-control/rgb-led || exit 1

 
if [ $1 -eq 1 ] && [ -x "/usr/lib/systemd/systemd-update-helper" ]; then 
    # Initial installation 
    /usr/lib/systemd/systemd-update-helper install-system-units uke-control.service uke-control-wake.service uke-control-cdc.service || : 
fi 

if /usr/bin/systemctl -q is-active dbus.service; then
    /usr/bin/busctl --system call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig >/dev/null || exit 1
fi
/usr/bin/udevadm control --reload >/dev/null 2>&1 || :
/usr/bin/systemctl daemon-reload >/dev/null 2>&1 || :
/usr/libexec/uke-control/torch-access || exit 1
/usr/bin/udevadm trigger --action=add --subsystem-match=leds --sysname-match=uke:white:torch >/dev/null 2>&1 || :
/usr/bin/udevadm trigger --action=add --subsystem-match=misc --sysname-match=uke-rgb >/dev/null 2>&1 || :

 
if [ $1 -eq 1 ] && [ -x "/usr/lib/systemd/systemd-update-helper" ]; then 
    # Initial installation 
    /usr/lib/systemd/systemd-update-helper install-user-units uke-control-moisture-notify.service || : 
fi 

) || exit $?
(
:

 
if [ $1 -eq 1 ] && [ -x "/usr/lib/systemd/systemd-update-helper" ]; then 
    # Initial installation 
    /usr/lib/systemd/systemd-update-helper install-system-units uke-touchscreen.service || : 
fi 


 
[ -x /usr/lib/systemd/systemd-sysctl ] && /usr/lib/systemd/systemd-sysctl --prefix=/kernel/kptr_restrict --prefix=/kernel/dmesg_restrict || : 

/usr/bin/udevadm control --reload >/dev/null 2>&1 || :

) || exit $?
(
:
if [ -d /run/systemd/system ] && [ -r /sys/firmware/devicetree/base/compatible ]; then
    /usr/bin/uke-kernel-update enable-seamless-policy || exit 1
    /usr/bin/uke-kernel-update migrate-automatic-policy || exit 1
fi

 
if [ $1 -eq 1 ] && [ -x "/usr/lib/systemd/systemd-update-helper" ]; then 
    # Initial installation 
    /usr/lib/systemd/systemd-update-helper install-system-units uke-userdata-accept.service || : 
fi 


) || exit $?
(
:

 
if [ $1 -eq 1 ] && [ -x "/usr/lib/systemd/systemd-update-helper" ]; then 
    # Initial installation 
    /usr/lib/systemd/systemd-update-helper install-system-units uke-root-grow.service uke-rtc-sync.service uke-rtc-sync.timer || : 
fi 


) || exit $?

# UKE_CONTROL_MOTION_POLICY_INSTALL_BEGIN
/usr/libexec/uke-control/motion-policy install || exit $?
if /usr/bin/selinuxenabled;then /usr/bin/restorecon /usr/libexec/uke-control/motion || exit $?;fi
# UKE_CONTROL_MOTION_POLICY_INSTALL_END

%posttrans -n uke-control
face_preset=%{_sharedstatedir}/uke-face-unlock/.socket-preset-v1
if ! test -e "$face_preset" && systemctl preset uke-face-unlock.socket; then
    install -m0600 /dev/null "$face_preset" || :
fi
if test -d /run/systemd/system && systemctl is-enabled --quiet uke-face-unlock.socket; then
    systemctl start uke-face-unlock.socket || :
fi
(
# UKE_CONTROL_POGO_RESTORE_BEGIN
/usr/libexec/uke-control/rpm-unit-migration restore pogo
# UKE_CONTROL_POGO_RESTORE_END
) || exit $?
(
# UKE_CONTROL_SSC_RESTORE_BEGIN
/usr/libexec/uke-control/rpm-unit-migration restore ssc
# UKE_CONTROL_SSC_RESTORE_END
) || exit $?
(
# UKE_CONTROL_ADAPTIVE_RESTORE_BEGIN
/usr/libexec/uke-control/rpm-unit-migration restore adaptive
# UKE_CONTROL_ADAPTIVE_RESTORE_END
) || exit $?
(
# UKE_CONTROL_BATTERY_RESTORE_BEGIN
/usr/libexec/uke-control/rpm-unit-migration restore battery
# UKE_CONTROL_BATTERY_RESTORE_END
) || exit $?
(
# UKE_CONTROL_CHARGE_RESTORE_BEGIN
/usr/libexec/uke-control/rpm-unit-migration restore charge
# UKE_CONTROL_CHARGE_RESTORE_END
) || exit $?
# Refresh an active protection process running the pre-upgrade executable.
(
unit=uke-charge-protection.service
helper=/usr/libexec/uke-charge-control
usb=/sys/class/power_supply/qcom-battmgr-usb
partner=/sys/class/typec/port0-partner
compatible=/sys/firmware/devicetree/base/compatible
[ -d /run/systemd/system ] &&
    /usr/bin/grep -zFxq xiaomi,uke "$compatible" &&
    /usr/bin/grep -zFxq qcom,sm7675 "$compatible" || exit 0
/usr/bin/systemctl is-active --quiet "$unit" || exit 0
pid=$(/usr/bin/systemctl show --value -p MainPID "$unit") || exit 0
case "$pid" in ''|0|*[!0-9]*) exit 0;; esac
case "$(/usr/bin/readlink -- "/proc/$pid/exe")" in "$helper"|"$helper (deleted)") ;; *) exit 0;; esac
if /usr/bin/cmp -s -- "/proc/$pid/exe" "$helper"; then
    exit 0
else
    [ "$?" = 1 ] || exit 0
fi
detached() {
    [ -r "$usb/online" ] && IFS= read -r online < "$usb/online" &&
        [ "$online" = 0 ] && [ ! -e "$partner" ]
}
detached || exit 0
/usr/bin/uke-control charge admission --json | /usr/bin/jq -e '
    .kind=="uke_charge_control_admission" and .profile_qualified==false and
    .threshold_admission_ready==true and .firmware_rpc_performed==false' >/dev/null || exit 0
/usr/bin/uke-control --json charge night-status | /usr/bin/jq -e '
    .kind=="uke_charge_night_schedule" and .active==false' >/dev/null || exit 0
[ "$(/usr/bin/systemctl show --value -p MainPID "$unit")" = "$pid" ] && detached || exit 0
/usr/bin/timeout -k 2s 20s /usr/bin/systemctl --job-mode=fail try-restart "$unit"
) || echo 'Uke Control could not restart the charge protection service.' >&2
# UKE_CONTROL_NFC_RULE_RELOAD
/usr/libexec/uke-control/rpm-unit-migration coldplug nfc-rules || :
(
:
# UKE_CONTROL_SPEAKER_RESTORE_BEGIN
/usr/libexec/uke-control/rpm-unit-migration restore speaker
# UKE_CONTROL_SPEAKER_RESTORE_END
) || exit $?
(
:
# Release the trace that earlier packages started automatically.
if [ -d /run/systemd/system ]; then
    /usr/bin/systemctl --no-block stop uke-shutdown-trace.service || :
fi
(
# UKE_CONTROL_LEGACY_BLUETOOTH_RESTORE_BEGIN
/usr/libexec/uke-control/rpm-unit-migration restore legacy-bluetooth
# UKE_CONTROL_LEGACY_BLUETOOTH_RESTORE_END
) || exit 1
(
# UKE_CONTROL_LEGACY_TOUCHSCREEN_RESTORE_BEGIN
/usr/libexec/uke-control/rpm-unit-migration restore legacy-touchscreen
# UKE_CONTROL_LEGACY_TOUCHSCREEN_RESTORE_END
) || exit 1

) || exit $?
(
:
if [ -d /run/systemd/system ] && [ -r /sys/firmware/devicetree/base/compatible ]; then
    /usr/libexec/senemos-uke/uke-install-profile reconcile || :
fi

if [ -d /run/systemd/system ] && [ -d /sys/firmware/devicetree/base/soc/qcom,spmi@c42d000/qcom,pmk8550@0/rtc@6100 ] && [ ! -e /sys/firmware/devicetree/base/soc/qcom,spmi@c42d000/qcom,pmk8550@0/rtc@6100/qcom,uefi-rtc-info ]; then
    systemctl daemon-reload || :
    systemctl --no-block start uke-rtc-counter-sync.timer || :
fi
) || exit $?
(
:
# UKE_CONTROL_TRANSFER_RESTORE_BEGIN
/usr/libexec/uke-control/rpm-unit-migration restore transfer
# UKE_CONTROL_TRANSFER_RESTORE_END
) || exit $?

(
# UKE_CONTROL_MOTION_RESTORE_BEGIN
/usr/libexec/uke-control/rpm-unit-migration restore motion
# UKE_CONTROL_MOTION_RESTORE_END
) || exit $?

# UKE_USB_RECOVERY31_POSTTRANS_BEGIN
if [ "${UKE_USB_RECOVERY_ON_UPDATE:-}" = disable ] && [ -d /run/systemd/system ]; then
    if /usr/bin/timeout --kill-after=2s 45s /usr/libexec/senemos-uke/uke-usb-network recovery-disable; then
        echo 'USB Ethernet recovery disabled'
    else
        echo 'USB Ethernet recovery disable did not complete; inspect the current policy and gadget' >&2
        exit 1
    fi
elif [ "${UKE_USB_RECOVERY_ON_UPDATE:-}" = enable ] && [ -d /run/systemd/system ]; then
    if /usr/bin/timeout --kill-after=2s 45s /usr/libexec/senemos-uke/uke-usb-network recovery-enable; then
        echo 'USB Ethernet recovery activation scheduled'
    else
        echo 'USB Ethernet recovery activation did not complete; inspect the existing firewall and link state' >&2
    fi
elif [ -d /run/systemd/system ] && [ -f /etc/senemos/usb-recovery ]; then
    if ! /usr/bin/timeout --kill-after=2s 45s /usr/libexec/senemos-uke/uke-usb-network recovery-refresh; then
        echo 'USB Ethernet recovery reconciliation did not complete' >&2
    fi
fi
# UKE_USB_RECOVERY31_POSTTRANS_END
%postun -n uke-control
%systemd_postun uke-face-unlock.socket
# UKE_SETUP_CDC23_POSTUN_BEGIN
%systemd_postun uke-control-setup-cdc.service uke-control-setup-console.service uke-control-setup-cdc-finish.service uke-control-setup-cdc-finish.path
# UKE_SETUP_CDC23_POSTUN_END
# Motion policy removal runs after the outgoing files have been processed.
/usr/libexec/.uke-control-motion-erase/policy-%{version} --finish-rpm-erase || exit $?
(
# UKE_CONTROL_MOTION_POSTUN_RESTORE_BEGIN
if [ -x /usr/libexec/uke-control/rpm-unit-migration ] && /usr/libexec/uke-control/rpm-unit-migration supports motion >/dev/null 2>&1; then
    /usr/libexec/uke-control/rpm-unit-migration restore-upgrade motion "$1"
    exit $?
fi
phase=restore-upgrade
# SPDX-License-Identifier: MIT
# Embedded package hooks. Only the owned, demand-activated Motion unit changes.
set -eu
export LC_ALL=C
state=/run/uke-control-motion-upgrade
unit=uke-control-motion.service
unit_file=/usr/lib/systemd/system/uke-control-motion.service
[ "$(/usr/bin/id -u)" = 0 ] || exit 1
[ -d /run/systemd/system ] || exit 0
valid_enabled() {
 case "$1" in enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime) return 0;;*) return 1;;esac
}
owned_unit() {
 [ -f "$unit_file" ] && [ ! -L "$unit_file" ] || return 1
 owners=$(/usr/bin/rpm -qf --qf '%%{NAME}\n' "$unit_file" 2>/dev/null) || return 1
 [ -n "$owners" ] || return 1
 while IFS= read -r owner;do [ "$owner" = uke-control ] || return 1;done <<OWNERS
$owners
OWNERS
}
read_record() {
 [ -d "$state" ] && [ ! -L "$state" ] &&
 [ "$(/usr/bin/stat -c '%%u:%%g:%%a' "$state")" = 0:0:700 ] || return 1
 [ -f "$state/unit" ] && [ ! -L "$state/unit" ] &&
 [ "$(/usr/bin/stat -c '%%u:%%g:%%a:%%h' "$state/unit")" = 0:0:600:1 ] || return 1
 [ "$(/usr/bin/find "$state" -mindepth 1 -maxdepth 1 | /usr/bin/wc -l)" = 1 ] || return 1
 [ "$(/usr/bin/wc -c < "$state/unit")" -le 256 ] &&
 [ "$(/usr/bin/wc -l < "$state/unit")" = 3 ] || return 1
 IFS=' ' read -r version saved extra < "$state/unit"
 [ "$version" = 1 ] && [ -z "$extra" ] || return 1
 case "$saved" in ''|*[!0-9]*) return 1;;esac
 [ "${#saved}" -le 10 ] || return 1
 now=$(/usr/bin/date +%%s) || return 1
 [ "$saved" -le "$now" ] && [ "$((now-saved))" -le 3600 ] || return 1
 enabled=$(/usr/bin/sed -n '2p' "$state/unit")
 active=$(/usr/bin/sed -n '3p' "$state/unit")
 valid_enabled "$enabled" || return 1
 case "$active" in active|inactive|failed) :;;*) return 1;;esac
}
clear_record() { /usr/bin/unlink "$state/unit" || return 1; /usr/bin/rmdir "$state" || return 1; }
refresh_manager() {
 /usr/bin/systemctl daemon-reload || return 1
 /usr/bin/busctl --system --timeout=5 call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig || return 1
}
case "$phase" in
 save-upgrade)
  case "${1-}" in ''|*[!0-9]*) exit 1;;esac
  if [ -e "$state" ] || [ -L "$state" ];then read_record || exit 1;exit 0;fi
  phase=save;;
 restore-upgrade)
  case "${1-}" in ''|*[!0-9]*) exit 1;;esac
  # A newer provider restores after its complete transaction, not here.
  if [ -e "$unit_file" ] || [ -L "$unit_file" ];then owned_unit || exit 1;exit 0;fi
  phase=restore;;
esac
case "$phase" in
 save)
  if [ -e "$state" ] || [ -L "$state" ];then exit 1;fi
  if [ ! -e "$unit_file" ] && [ ! -L "$unit_file" ];then exit 0;fi
  owned_unit || exit 1
  enabled=$(/usr/bin/systemctl is-enabled "$unit" 2>/dev/null) || :
  active=$(/usr/bin/systemctl is-active "$unit" 2>/dev/null) || :
  valid_enabled "$enabled" || exit 1
  case "$active" in active|inactive|failed) :;;*) exit 1;;esac
  /usr/bin/mkdir -m700 "$state" || exit 1
  captured=$(/usr/bin/date +%%s) || exit 1
  (umask 077;printf '1 %%s\n%%s\n%%s\n' "$captured" "$enabled" "$active" > "$state/unit") || exit 1
  read_record || exit 1
  # Stop while the outgoing executable and its recovery action still exist.
  if [ "$active" = active ];then /usr/bin/systemctl stop "$unit" || exit 1;fi
  ;;
 restore)
  has_record=no
  if [ -e "$state" ] || [ -L "$state" ];then read_record || exit 1;has_record=yes;fi
  if [ -e "$unit_file" ] || [ -L "$unit_file" ];then owned_unit || exit 1;fi
  # New installs also need the bus activation and policy configuration re-read.
  refresh_manager || exit 1
  if [ "$has_record" = no ];then exit 0;fi
  if [ ! -e "$unit_file" ] && [ ! -L "$unit_file" ];then clear_record || exit 1;exit 0;fi
  current=$(/usr/bin/systemctl is-enabled "$unit" 2>/dev/null) || :
  valid_enabled "$current" || exit 1
  case "$enabled:$current" in *masked*) clear_record || exit 1;exit 0;;esac
  if [ "$active" = active ];then
   running=$(/usr/bin/systemctl is-active "$unit" 2>/dev/null) || :
   case "$running" in
    active) :;;
    inactive|failed) /usr/bin/systemctl start "$unit" || exit 1;;
    *) exit 1;;
   esac
  fi
  clear_record || exit 1
  ;;
 *) exit 1;;
esac
# UKE_CONTROL_MOTION_POSTUN_RESTORE_END
) || exit $?
%systemd_postun uke-pogo-auth.service
%systemd_user_postun uke-pogo-desktop.service
%udev_rules_update
(
# UKE_CONTROL_POGO_POSTUN_RESTORE_BEGIN
if [ -x /usr/libexec/uke-control/rpm-unit-migration ] && /usr/libexec/uke-control/rpm-unit-migration supports pogo >/dev/null 2>&1; then
    /usr/libexec/uke-control/rpm-unit-migration restore-upgrade pogo "$1"
    exit $?
fi
phase=restore-upgrade
# SPDX-License-Identifier: MIT
# Embedded in Control RPM pre/posttrans. No hardware or TEE operation.
set -eu
export LC_ALL=C
state_dir=/run/uke-control-pogo-migration
[ "$(/usr/bin/id -u)" = 0 ] || exit 1
[ -d /run/systemd/system ] || exit 0
valid_enabled() {
 case "$1" in enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime) return 0;; *) return 1;; esac
}
valid_active() {
 case "$1" in active|inactive|failed|activating|deactivating|reloading) return 0;; *) return 1;; esac
}
control() {
 scope=$1;shift
 case "$scope" in
  system) /usr/bin/systemctl "$@" uke-pogo-auth.service;;
  user-*) session_uid=${scope#user-};case "$session_uid" in ''|*[!0-9]*) return 1;;esac
   /usr/bin/systemctl --user --machine="$session_uid@.host" "$@" uke-pogo-desktop.service;;
  *) return 1;;
 esac
}
private_directory() {
 [ -d "$state_dir" ] && [ ! -L "$state_dir" ] &&
 [ "$(/usr/bin/stat -c %%u "$state_dir")" = 0 ] &&
 [ "$(/usr/bin/stat -c %%a "$state_dir")" = 700 ]
}
snapshot() {
 target=$1
 enabled=$(control "$target" is-enabled 2>/dev/null) || :
 active=$(control "$target" is-active 2>/dev/null) || :
 valid_enabled "$enabled" && valid_active "$active" || return 1
 (umask 077;printf '%%s\n%%s\n' "$enabled" "$active" > "$state_dir/$target")
}
known_owner() {
 owners=$(/usr/bin/rpm -qf --qf '%%{NAME}\n' "$1" 2>/dev/null) || return 1
 [ -n "$owners" ] || return 1
 while IFS= read -r owner;do
  case "$owner" in "$2"|uke-control) :;; *) return 1;;esac
 done <<OWNERS
$owners
OWNERS
}
case "$phase" in
 save-upgrade|restore-upgrade)
  case "${1-}" in ''|*[!0-9]*) exit 1;;esac
  [ "$1" -gt 0 ] || exit 0
  if [ "$phase" = save-upgrade ];then
   if [ -e "$state_dir" ] || [ -L "$state_dir" ];then
    private_directory && [ -f "$state_dir/complete" ] && [ ! -L "$state_dir/complete" ] &&
     [ "$(/usr/bin/cat "$state_dir/complete")" = 1 ] || exit 1
    # A newer provider's pre already captured the pre-transaction preference.
    exit 0
   fi
   phase=save
  else phase=restore;fi
 ;;
esac
case "$phase" in
 save)
  auth=no;desktop=no
  if known_owner /usr/libexec/uke-pogo-auth uke-pogo-auth;then auth=yes;fi
  if known_owner /usr/libexec/uke-pogo-desktop uke-pogo-desktop;then desktop=yes;fi
  [ "$auth" = yes ] || [ "$desktop" = yes ] || exit 0
  [ ! -e "$state_dir" ] && [ ! -L "$state_dir" ] || exit 1
  /usr/bin/mkdir -m700 "$state_dir"
  [ "$auth" != yes ] || snapshot system
  if [ "$desktop" = yes ];then
   for session_dir in /run/user/*;do
    [ -d "$session_dir" ] && [ ! -L "$session_dir" ] && [ -S "$session_dir/bus" ] || continue
    session_uid=${session_dir##*/};case "$session_uid" in ''|*[!0-9]*) continue;;esac
    snapshot "user-$session_uid"
   done
  fi
  (umask 077;printf '1\n' > "$state_dir/complete")
  ;;
 restore)
  [ -e "$state_dir" ] || [ -L "$state_dir" ] || exit 0
  private_directory || exit 1
  [ -f "$state_dir/complete" ] && [ ! -L "$state_dir/complete" ] &&
   [ "$(/usr/bin/cat "$state_dir/complete")" = 1 ] || exit 1
  /usr/bin/systemctl daemon-reload || exit 1
  for entry in "$state_dir"/*;do
   [ "$entry" != "$state_dir/complete" ] || continue
   [ -f "$entry" ] && [ ! -L "$entry" ] && [ "$(/usr/bin/stat -c %%u "$entry")" = 0 ] &&
    [ "$(/usr/bin/stat -c %%a "$entry")" = 600 ] || exit 1
   target=${entry##*/}
   case "$target" in
    system) ;;
    user-*) session_uid=${target#user-};case "$session_uid" in ''|*[!0-9]*) exit 1;;esac
     # A session which logged out cannot be restarted by a package transaction.
     [ -S "/run/user/$session_uid/bus" ] || { /usr/bin/unlink "$entry";continue; }
     /usr/bin/systemctl --user --machine="$session_uid@.host" daemon-reload || exit 1;;
    *) exit 1;;
   esac
   [ "$(/usr/bin/wc -l < "$entry")" = 2 ] || exit 1
   enabled=$(/usr/bin/sed -n '1p' "$entry")
   active=$(/usr/bin/sed -n '2p' "$entry")
   valid_enabled "$enabled" && valid_active "$active" || exit 1
   current=$(control "$target" is-enabled 2>/dev/null) || :
   valid_enabled "$current" || exit 1
   case "$enabled:$current" in *masked*) /usr/bin/unlink "$entry";continue;;esac
   case "$enabled" in
    enabled) control "$target" enable || exit 1;;
    enabled-runtime) control "$target" enable --runtime || exit 1;;
   esac
   case "$active" in active|activating|reloading)
    running=$(control "$target" is-active 2>/dev/null) || :
    case "$running" in
     active|activating|reloading) control "$target" try-restart || exit 1;;
     inactive|failed) control "$target" start || exit 1;;
     deactivating) :;;
     *) exit 1;;
    esac
   ;;esac
   /usr/bin/unlink "$entry"
  done
  /usr/bin/unlink "$state_dir/complete"
  /usr/bin/rmdir "$state_dir"
  ;;
 *) exit 1;;
esac
# UKE_CONTROL_POGO_POSTUN_RESTORE_END
) || exit $?

(
# UKE_FASTRPC_MOUNT_POSTUN_BEGIN
# SPDX-License-Identifier: MIT
# Embedded RPM postun body; source template, never installed as a helper.
# Incoming Control6 captures the five service states in its pre scriptlet.
# Keep a retained provider's warm RAM mount across upgrades and reinstalls.
# If the incoming package no longer owns the mount, stop its readers before
# unmounting; incoming posttrans/refresh restores the captured service states.
if [ -d /run/systemd/system ] &&
   [ ! -f '/usr/lib/systemd/system/run-uke\x2dssc-fedora.mount' ]; then
    pending=''
    for unit in uke-ssc-sensors.service uke-ssc-root.service uke-ssc-cache.service 'run-uke\x2dssc-fedora.mount'; do
        state=$(/usr/bin/systemctl show --property=ActiveState --value "$unit") || exit $?
        case "$state" in
            inactive) :;;
            active|reloading|refreshing|activating|deactivating|maintenance|failed) pending="$pending $unit";;
            *) exit 1;;
        esac
    done
    if [ -n "$pending" ]; then
        set -f
        /usr/bin/systemctl stop $pending || exit $?
    fi
fi
# UKE_FASTRPC_MOUNT_POSTUN_END
) || exit $?
%systemd_postun uke-adaptive-display.target
%systemd_postun uke-battery.service
%systemd_postun uke-charge-control.service uke-charge-automatic.service uke-charge-protection.service uke-charge-night.service uke-mi-fc2.service
(
:

 
if [ $1 -ge 1 ] && [ -x "/usr/lib/systemd/systemd-update-helper" ]; then 
    # Package upgrade, not uninstall 
    /usr/lib/systemd/systemd-update-helper mark-restart-system-units uke-control-rgb.service || : 
fi 

if [ "$1" = 0 ]; then
    if [ -c /dev/uke-rgb ] && [ ! -L /dev/uke-rgb ]; then chown root:root /dev/uke-rgb; chmod 0600 /dev/uke-rgb; fi
    /usr/bin/semodule -r uke_control_rgb >/dev/null 2>&1 || :
    /usr/bin/restorecon /dev/uke-rgb >/dev/null 2>&1 || :
fi

 

/usr/bin/udevadm control --reload >/dev/null 2>&1 || :

 
if [ $1 -ge 1 ] && [ -x "/usr/lib/systemd/systemd-update-helper" ]; then 
    # Package upgrade, not uninstall 
    /usr/lib/systemd/systemd-update-helper mark-restart-user-units uke-control-moisture-notify.service || : 
fi 


) || exit $?
(
:

 
if [ $1 -ge 1 ] && [ -x "/usr/lib/systemd/systemd-update-helper" ]; then 
    # Package upgrade, not uninstall 
    /usr/lib/systemd/systemd-update-helper mark-restart-system-units uke-touchscreen.service || : 
fi 

/usr/bin/udevadm control --reload >/dev/null 2>&1 || :

) || exit $?
(
:

 


) || exit $?
(
:

 


) || exit $?

%pre -n uke-control
(
# UKE_CONTROL_POGO_SAVE_BEGIN
if [ -x /usr/libexec/uke-control/rpm-unit-migration ] && /usr/libexec/uke-control/rpm-unit-migration supports pogo >/dev/null 2>&1; then
    /usr/libexec/uke-control/rpm-unit-migration save pogo
    exit $?
fi
phase=save
# SPDX-License-Identifier: MIT
# Embedded in Control RPM pre/posttrans. No hardware or TEE operation.
set -eu
export LC_ALL=C
state_dir=/run/uke-control-pogo-migration
[ "$(/usr/bin/id -u)" = 0 ] || exit 1
[ -d /run/systemd/system ] || exit 0
valid_enabled() {
 case "$1" in enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime) return 0;; *) return 1;; esac
}
valid_active() {
 case "$1" in active|inactive|failed|activating|deactivating|reloading) return 0;; *) return 1;; esac
}
control() {
 scope=$1;shift
 case "$scope" in
  system) /usr/bin/systemctl "$@" uke-pogo-auth.service;;
  user-*) session_uid=${scope#user-};case "$session_uid" in ''|*[!0-9]*) return 1;;esac
   /usr/bin/systemctl --user --machine="$session_uid@.host" "$@" uke-pogo-desktop.service;;
  *) return 1;;
 esac
}
private_directory() {
 [ -d "$state_dir" ] && [ ! -L "$state_dir" ] &&
 [ "$(/usr/bin/stat -c %%u "$state_dir")" = 0 ] &&
 [ "$(/usr/bin/stat -c %%a "$state_dir")" = 700 ]
}
snapshot() {
 target=$1
 enabled=$(control "$target" is-enabled 2>/dev/null) || :
 active=$(control "$target" is-active 2>/dev/null) || :
 valid_enabled "$enabled" && valid_active "$active" || return 1
 (umask 077;printf '%%s\n%%s\n' "$enabled" "$active" > "$state_dir/$target")
}
known_owner() {
 owners=$(/usr/bin/rpm -qf --qf '%%{NAME}\n' "$1" 2>/dev/null) || return 1
 [ -n "$owners" ] || return 1
 while IFS= read -r owner;do
  case "$owner" in "$2"|uke-control) :;; *) return 1;;esac
 done <<OWNERS
$owners
OWNERS
}
case "$phase" in
 save-upgrade|restore-upgrade)
  case "${1-}" in ''|*[!0-9]*) exit 1;;esac
  [ "$1" -gt 0 ] || exit 0
  if [ "$phase" = save-upgrade ];then
   if [ -e "$state_dir" ] || [ -L "$state_dir" ];then
    private_directory && [ -f "$state_dir/complete" ] && [ ! -L "$state_dir/complete" ] &&
     [ "$(/usr/bin/cat "$state_dir/complete")" = 1 ] || exit 1
    # A newer provider's pre already captured the pre-transaction preference.
    exit 0
   fi
   phase=save
  else phase=restore;fi
 ;;
esac
case "$phase" in
 save)
  auth=no;desktop=no
  if known_owner /usr/libexec/uke-pogo-auth uke-pogo-auth;then auth=yes;fi
  if known_owner /usr/libexec/uke-pogo-desktop uke-pogo-desktop;then desktop=yes;fi
  [ "$auth" = yes ] || [ "$desktop" = yes ] || exit 0
  [ ! -e "$state_dir" ] && [ ! -L "$state_dir" ] || exit 1
  /usr/bin/mkdir -m700 "$state_dir"
  [ "$auth" != yes ] || snapshot system
  if [ "$desktop" = yes ];then
   for session_dir in /run/user/*;do
    [ -d "$session_dir" ] && [ ! -L "$session_dir" ] && [ -S "$session_dir/bus" ] || continue
    session_uid=${session_dir##*/};case "$session_uid" in ''|*[!0-9]*) continue;;esac
    snapshot "user-$session_uid"
   done
  fi
  (umask 077;printf '1\n' > "$state_dir/complete")
  ;;
 restore)
  [ -e "$state_dir" ] || [ -L "$state_dir" ] || exit 0
  private_directory || exit 1
  [ -f "$state_dir/complete" ] && [ ! -L "$state_dir/complete" ] &&
   [ "$(/usr/bin/cat "$state_dir/complete")" = 1 ] || exit 1
  /usr/bin/systemctl daemon-reload || exit 1
  for entry in "$state_dir"/*;do
   [ "$entry" != "$state_dir/complete" ] || continue
   [ -f "$entry" ] && [ ! -L "$entry" ] && [ "$(/usr/bin/stat -c %%u "$entry")" = 0 ] &&
    [ "$(/usr/bin/stat -c %%a "$entry")" = 600 ] || exit 1
   target=${entry##*/}
   case "$target" in
    system) ;;
    user-*) session_uid=${target#user-};case "$session_uid" in ''|*[!0-9]*) exit 1;;esac
     # A session which logged out cannot be restarted by a package transaction.
     [ -S "/run/user/$session_uid/bus" ] || { /usr/bin/unlink "$entry";continue; }
     /usr/bin/systemctl --user --machine="$session_uid@.host" daemon-reload || exit 1;;
    *) exit 1;;
   esac
   [ "$(/usr/bin/wc -l < "$entry")" = 2 ] || exit 1
   enabled=$(/usr/bin/sed -n '1p' "$entry")
   active=$(/usr/bin/sed -n '2p' "$entry")
   valid_enabled "$enabled" && valid_active "$active" || exit 1
   current=$(control "$target" is-enabled 2>/dev/null) || :
   valid_enabled "$current" || exit 1
   case "$enabled:$current" in *masked*) /usr/bin/unlink "$entry";continue;;esac
   case "$enabled" in
    enabled) control "$target" enable || exit 1;;
    enabled-runtime) control "$target" enable --runtime || exit 1;;
   esac
   case "$active" in active|activating|reloading)
    running=$(control "$target" is-active 2>/dev/null) || :
    case "$running" in
     active|activating|reloading) control "$target" try-restart || exit 1;;
     inactive|failed) control "$target" start || exit 1;;
     deactivating) :;;
     *) exit 1;;
    esac
   ;;esac
   /usr/bin/unlink "$entry"
  done
  /usr/bin/unlink "$state_dir/complete"
  /usr/bin/rmdir "$state_dir"
  ;;
 *) exit 1;;
esac
# UKE_CONTROL_POGO_SAVE_END
) || exit $?
(
# UKE_CONTROL_SSC_SAVE_BEGIN
if [ -x /usr/libexec/uke-control/rpm-unit-migration ]; then
    /usr/libexec/uke-control/rpm-unit-migration save ssc "$1"
    exit $?
fi
phase=save
# SPDX-License-Identifier: MIT
# Embedded in RPM pre/posttrans; no hardware access or continuous worker.
set -eu
set -f
export LC_ALL=C
state_dir=/run/uke-control-ssc-migration
units='uke-ssc-cache.service uke-ssc-root.service uke-ssc-sensors.service iio-sensor-proxy.service uke-adaptive-display.target'
[ "$(/usr/bin/id -u)" = 0 ] || exit 1
[ -d /run/systemd/system ] || exit 0
valid_enabled() {
    case "$1" in enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime) return 0;; *) return 1;; esac
}
valid_unit() {
    case "$1" in uke-ssc-cache.service|uke-ssc-root.service|uke-ssc-sensors.service|iio-sensor-proxy.service|uke-adaptive-display.target) return 0;; *) return 1;; esac
}
enabled_state() {
    value=$(/usr/bin/systemctl is-enabled "$1" 2>/dev/null) || :
    valid_enabled "$value" || return 1
    printf '%%s\n' "$value"
}
case "$phase" in
save)
    old=$(/usr/bin/rpm -q --qf '%%{NAME}' uke-ssc-fileservice 2>/dev/null) || old=''
    if [ "$old" != uke-ssc-fileservice ];then
        old=$(/usr/bin/rpm -qf --qf '%%{NAME}' /usr/lib/systemd/system/uke-ssc-root.service 2>/dev/null) || exit 0
        [ "$old" = uke-control ] || exit 0
    fi
    [ ! -e "$state_dir" ] && [ ! -L "$state_dir" ] || exit 1
    snapshot=''
    for unit in $units;do
        enabled=$(enabled_state "$unit") || exit 1
        active=$(/usr/bin/systemctl show --property=ActiveState --value "$unit") || exit 1
        case "$active" in active|inactive|failed) :;; *) exit 1;; esac
        if [ "$active" = active ];then
            case "$enabled" in masked|masked-runtime) exit 1;; esac
        fi
        snapshot="$snapshot$unit $active $enabled
"
    done
    /usr/bin/install -d -m700 "$state_dir"
    [ "$(/usr/bin/stat -c '%%u:%%g:%%a' "$state_dir")" = 0:0:700 ] || exit 1
    temporary=$state_dir/units.tmp
    (umask 077;printf 'v1 %%s\n%%s' "$(/usr/bin/date +%%s)" "$snapshot" > "$temporary")
    /usr/bin/mv -T "$temporary" "$state_dir/units"
    ;;
restore)
    [ -e "$state_dir" ] || { [ ! -L "$state_dir" ] && exit 0;exit 1; }
    record=$state_dir/units
    [ -d "$state_dir" ] && [ ! -L "$state_dir" ] && [ -f "$record" ] && [ ! -L "$record" ] || exit 1
    [ "$(/usr/bin/stat -c '%%u:%%g:%%a' "$state_dir")" = 0:0:700 ] || exit 1
    [ "$(/usr/bin/stat -c '%%u:%%g:%%a:%%h' "$record")" = 0:0:600:1 ] || exit 1
    [ "$(/usr/bin/wc -c < "$record")" -le 1024 ] || exit 1
    /usr/bin/awk '
      NR==1 {if(NF!=2 || $1!="v1" || $2!~/^[0-9]+$/)exit 1;next}
      {if(NF!=3 || seen[$1]++ || $1!~/^((uke-ssc-(cache|root|sensors)|iio-sensor-proxy)[.]service|uke-adaptive-display[.]target)$/ ||
          $2!~/^(active|inactive|failed)$/ || $3!~/^(enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime)$/ ||
          ($2=="active" && $3~/^masked/))exit 1;n++}
      END{if(NR!=6 || n!=5)exit 1}' "$record" || exit 1
    timestamp=$(/usr/bin/awk 'NR==1{print $2}' "$record")
    now=$(/usr/bin/date +%%s)
    [ "$timestamp" -le "$now" ] && [ "$((now-timestamp))" -le 3600 ] || exit 1
    /usr/bin/systemctl daemon-reload
    /usr/bin/tail -n +2 "$record" | while IFS=' ' read -r unit active enabled;do
        valid_unit "$unit" || exit 1
        current=$(enabled_state "$unit") || exit 1
        # A new explicit mask during the transaction always takes precedence.
        case "$current" in masked|masked-runtime) continue;; esac
        case "$enabled" in
            enabled) /usr/bin/systemctl --no-reload enable "$unit";;
            enabled-runtime) /usr/bin/systemctl --no-reload enable --runtime "$unit";;
            masked) /usr/bin/systemctl --no-reload mask "$unit";;
            masked-runtime) /usr/bin/systemctl --no-reload mask --runtime "$unit";;
            disabled|static|indirect) :;;
        esac
        case "$enabled" in masked|masked-runtime) continue;; esac
        [ "$active" != active ] || /usr/bin/systemctl start "$unit" || exit 1
    done
    /usr/bin/rm -- "$record"
    /usr/bin/rmdir -- "$state_dir"
    ;;
*) exit 1;;
esac
# UKE_CONTROL_SSC_SAVE_END
) || exit $?
(
# UKE_CONTROL_ADAPTIVE_SAVE_BEGIN
if [ -x /usr/libexec/uke-control/rpm-unit-migration ]; then
    /usr/libexec/uke-control/rpm-unit-migration save adaptive "$1"
    exit $?
fi
phase=save
# SPDX-License-Identifier: MIT
# Embedded in RPM pre/posttrans; no hardware access or continuous worker.
set -eu
set -f
export LC_ALL=C
state_dir=/run/uke-control-adaptive-migration
units='uke-adaptive-display.target'
[ "$(/usr/bin/id -u)" = 0 ] || exit 1
[ -d /run/systemd/system ] || exit 0
valid_enabled() {
    case "$1" in enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime) return 0;; *) return 1;; esac
}
valid_unit() {
    case "$1" in uke-adaptive-display.target) return 0;; *) return 1;; esac
}
enabled_state() {
    value=$(/usr/bin/systemctl is-enabled "$1" 2>/dev/null) || :
    valid_enabled "$value" || return 1
    printf '%%s\n' "$value"
}
case "$phase" in
save)
    old=$(/usr/bin/rpm -q --qf '%%{NAME}' uke-adaptive-display 2>/dev/null) || exit 0
    [ "$old" = uke-adaptive-display ] || exit 0
    [ ! -e "$state_dir" ] && [ ! -L "$state_dir" ] || exit 1
    snapshot=''
    for unit in $units;do
        enabled=$(enabled_state "$unit") || exit 1
        active=$(/usr/bin/systemctl show --property=ActiveState --value "$unit") || exit 1
        case "$active" in active|inactive|failed) :;; *) exit 1;; esac
        if [ "$active" = active ];then
            case "$enabled" in masked|masked-runtime) exit 1;; esac
        fi
        snapshot="$snapshot$unit $active $enabled
"
    done
    /usr/bin/install -d -m700 "$state_dir"
    [ "$(/usr/bin/stat -c '%%u:%%g:%%a' "$state_dir")" = 0:0:700 ] || exit 1
    temporary=$state_dir/units.tmp
    (umask 077;printf 'v1 %%s\n%%s' "$(/usr/bin/date +%%s)" "$snapshot" > "$temporary")
    /usr/bin/mv -T "$temporary" "$state_dir/units"
    ;;
restore)
    [ -e "$state_dir" ] || { [ ! -L "$state_dir" ] && exit 0;exit 1; }
    record=$state_dir/units
    [ -d "$state_dir" ] && [ ! -L "$state_dir" ] && [ -f "$record" ] && [ ! -L "$record" ] || exit 1
    [ "$(/usr/bin/stat -c '%%u:%%g:%%a' "$state_dir")" = 0:0:700 ] || exit 1
    [ "$(/usr/bin/stat -c '%%u:%%g:%%a:%%h' "$record")" = 0:0:600:1 ] || exit 1
    [ "$(/usr/bin/wc -c < "$record")" -le 1024 ] || exit 1
    /usr/bin/awk '
      NR==1 {if(NF!=2 || $1!="v1" || $2!~/^[0-9]+$/)exit 1;next}
      {if(NF!=3 || seen[$1]++ || $1!~/^uke-adaptive-display[.]target$/ ||
          $2!~/^(active|inactive|failed)$/ || $3!~/^(enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime)$/ ||
          ($2=="active" && $3~/^masked/))exit 1;n++}
      END{if(NR!=2 || n!=1)exit 1}' "$record" || exit 1
    timestamp=$(/usr/bin/awk 'NR==1{print $2}' "$record")
    now=$(/usr/bin/date +%%s)
    [ "$timestamp" -le "$now" ] && [ "$((now-timestamp))" -le 3600 ] || exit 1
    /usr/bin/systemctl daemon-reload
    /usr/bin/tail -n +2 "$record" | while IFS=' ' read -r unit active enabled;do
        valid_unit "$unit" || exit 1
        current=$(enabled_state "$unit") || exit 1
        # A new explicit mask during the transaction always takes precedence.
        case "$current" in masked|masked-runtime) continue;; esac
        case "$enabled" in
            enabled) /usr/bin/systemctl --no-reload enable "$unit";;
            enabled-runtime) /usr/bin/systemctl --no-reload enable --runtime "$unit";;
            masked) /usr/bin/systemctl --no-reload mask "$unit";;
            masked-runtime) /usr/bin/systemctl --no-reload mask --runtime "$unit";;
            disabled|static|indirect) :;;
        esac
        case "$enabled" in masked|masked-runtime) continue;; esac
        [ "$active" != active ] || /usr/bin/systemctl start "$unit" || exit 1
    done
    /usr/bin/rm -- "$record"
    /usr/bin/rmdir -- "$state_dir"
    ;;
*) exit 1;;
esac
# UKE_CONTROL_ADAPTIVE_SAVE_END
) || exit $?
%sysusers_create_compat %{SOURCE54}
(
# UKE_CONTROL_BATTERY_SAVE_BEGIN
if [ -x /usr/libexec/uke-control/rpm-unit-migration ]; then
    /usr/libexec/uke-control/rpm-unit-migration save battery "$1"
    exit $?
fi
phase=save
# SPDX-License-Identifier: MIT
# Embedded in RPM pre/posttrans; no hardware access or continuous worker.
set -eu
set -f
export LC_ALL=C
state_dir=/run/uke-control-battery-migration
units='uke-battery.service'
[ "$(/usr/bin/id -u)" = 0 ] || exit 1
[ -d /run/systemd/system ] || exit 0
valid_enabled() {
    case "$1" in enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime) return 0;; *) return 1;; esac
}
valid_unit() {
    case "$1" in uke-battery.service) return 0;; *) return 1;; esac
}
enabled_state() {
    value=$(/usr/bin/systemctl is-enabled "$1" 2>/dev/null) || :
    valid_enabled "$value" || return 1
    printf '%%s\n' "$value"
}
case "$phase" in
save)
    old=$(/usr/bin/rpm -q --qf '%%{NAME}' uke-battery-observer 2>/dev/null) || exit 0
    [ "$old" = uke-battery-observer ] || exit 0
    [ ! -e "$state_dir" ] && [ ! -L "$state_dir" ] || exit 1
    snapshot=''
    for unit in $units;do
        enabled=$(enabled_state "$unit") || exit 1
        active=$(/usr/bin/systemctl show --property=ActiveState --value "$unit") || exit 1
        case "$active" in active|inactive|failed) :;; *) exit 1;; esac
        if [ "$active" = active ];then
            case "$enabled" in masked|masked-runtime) exit 1;; esac
        fi
        snapshot="$snapshot$unit $active $enabled
"
    done
    /usr/bin/install -d -m700 "$state_dir"
    [ "$(/usr/bin/stat -c '%%u:%%g:%%a' "$state_dir")" = 0:0:700 ] || exit 1
    temporary=$state_dir/units.tmp
    (umask 077;printf 'v1 %%s\n%%s' "$(/usr/bin/date +%%s)" "$snapshot" > "$temporary")
    /usr/bin/mv -T "$temporary" "$state_dir/units"
    ;;
restore)
    [ -e "$state_dir" ] || { [ ! -L "$state_dir" ] && exit 0;exit 1; }
    record=$state_dir/units
    [ -d "$state_dir" ] && [ ! -L "$state_dir" ] && [ -f "$record" ] && [ ! -L "$record" ] || exit 1
    [ "$(/usr/bin/stat -c '%%u:%%g:%%a' "$state_dir")" = 0:0:700 ] || exit 1
    [ "$(/usr/bin/stat -c '%%u:%%g:%%a:%%h' "$record")" = 0:0:600:1 ] || exit 1
    [ "$(/usr/bin/wc -c < "$record")" -le 1024 ] || exit 1
    /usr/bin/awk '
      NR==1 {if(NF!=2 || $1!="v1" || $2!~/^[0-9]+$/)exit 1;next}
      {if(NF!=3 || seen[$1]++ || $1!~/^uke-battery[.]service$/ ||
          $2!~/^(active|inactive|failed)$/ || $3!~/^(enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime)$/ ||
          ($2=="active" && $3~/^masked/))exit 1;n++}
      END{if(NR!=2 || n!=1)exit 1}' "$record" || exit 1
    timestamp=$(/usr/bin/awk 'NR==1{print $2}' "$record")
    now=$(/usr/bin/date +%%s)
    [ "$timestamp" -le "$now" ] && [ "$((now-timestamp))" -le 3600 ] || exit 1
    /usr/bin/systemctl daemon-reload
    /usr/bin/tail -n +2 "$record" | while IFS=' ' read -r unit active enabled;do
        valid_unit "$unit" || exit 1
        current=$(enabled_state "$unit") || exit 1
        # A new explicit mask during the transaction always takes precedence.
        case "$current" in masked|masked-runtime) continue;; esac
        case "$enabled" in
            enabled) /usr/bin/systemctl --no-reload enable "$unit";;
            enabled-runtime) /usr/bin/systemctl --no-reload enable --runtime "$unit";;
            masked) /usr/bin/systemctl --no-reload mask "$unit";;
            masked-runtime) /usr/bin/systemctl --no-reload mask --runtime "$unit";;
            disabled|static|indirect) :;;
        esac
        case "$enabled" in masked|masked-runtime) continue;; esac
        [ "$active" != active ] || /usr/bin/systemctl start "$unit" || exit 1
    done
    /usr/bin/rm -- "$record"
    /usr/bin/rmdir -- "$state_dir"
    ;;
*) exit 1;;
esac
# UKE_CONTROL_BATTERY_SAVE_END
) || exit $?
(
# UKE_CONTROL_CHARGE_SAVE_BEGIN
if [ -x /usr/libexec/uke-control/rpm-unit-migration ]; then
    /usr/libexec/uke-control/rpm-unit-migration save charge "$1"
    exit $?
fi
phase=save
# SPDX-License-Identifier: MIT
# Embedded in RPM pre/posttrans; no hardware access or continuous worker.
set -eu
set -f
export LC_ALL=C
state_dir=/run/uke-control-charge-migration
units='uke-charge-control.service uke-charge-automatic.service uke-charge-protection.service'
[ "$(/usr/bin/id -u)" = 0 ] || exit 1
[ -d /run/systemd/system ] || exit 0
valid_enabled() {
    case "$1" in enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime) return 0;; *) return 1;; esac
}
valid_unit() {
    case "$1" in uke-charge-control.service|uke-charge-automatic.service|uke-charge-protection.service) return 0;; *) return 1;; esac
}
enabled_state() {
    value=$(/usr/bin/systemctl is-enabled "$1" 2>/dev/null) || :
    valid_enabled "$value" || return 1
    printf '%%s\n' "$value"
}
case "$phase" in
save)
    old=$(/usr/bin/rpm -q --qf '%%{NAME}' uke-charge-control 2>/dev/null) || exit 0
    [ "$old" = uke-charge-control ] || exit 0
    [ ! -e "$state_dir" ] && [ ! -L "$state_dir" ] || exit 1
    snapshot=''
    for unit in $units;do
        enabled=$(enabled_state "$unit") || exit 1
        active=$(/usr/bin/systemctl show --property=ActiveState --value "$unit") || exit 1
        case "$active" in active|inactive|failed) :;; *) exit 1;; esac
        if [ "$active" = active ];then
            case "$enabled" in masked|masked-runtime) exit 1;; esac
        fi
        snapshot="$snapshot$unit $active $enabled
"
    done
    /usr/bin/install -d -m700 "$state_dir"
    [ "$(/usr/bin/stat -c '%%u:%%g:%%a' "$state_dir")" = 0:0:700 ] || exit 1
    temporary=$state_dir/units.tmp
    (umask 077;printf 'v1 %%s\n%%s' "$(/usr/bin/date +%%s)" "$snapshot" > "$temporary")
    /usr/bin/mv -T "$temporary" "$state_dir/units"
    ;;
restore)
    [ -e "$state_dir" ] || { [ ! -L "$state_dir" ] && exit 0;exit 1; }
    record=$state_dir/units
    [ -d "$state_dir" ] && [ ! -L "$state_dir" ] && [ -f "$record" ] && [ ! -L "$record" ] || exit 1
    [ "$(/usr/bin/stat -c '%%u:%%g:%%a' "$state_dir")" = 0:0:700 ] || exit 1
    [ "$(/usr/bin/stat -c '%%u:%%g:%%a:%%h' "$record")" = 0:0:600:1 ] || exit 1
    [ "$(/usr/bin/wc -c < "$record")" -le 1024 ] || exit 1
    /usr/bin/awk '
      NR==1 {if(NF!=2 || $1!="v1" || $2!~/^[0-9]+$/)exit 1;next}
      {if(NF!=3 || seen[$1]++ || $1!~/^uke-charge-(control|automatic|protection)[.]service$/ ||
          $2!~/^(active|inactive|failed)$/ || $3!~/^(enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime)$/ ||
          ($2=="active" && $3~/^masked/))exit 1;n++}
      END{if(NR!=4 || n!=3)exit 1}' "$record" || exit 1
    timestamp=$(/usr/bin/awk 'NR==1{print $2}' "$record")
    now=$(/usr/bin/date +%%s)
    [ "$timestamp" -le "$now" ] && [ "$((now-timestamp))" -le 3600 ] || exit 1
    /usr/bin/systemctl daemon-reload
    /usr/bin/tail -n +2 "$record" | while IFS=' ' read -r unit active enabled;do
        valid_unit "$unit" || exit 1
        current=$(enabled_state "$unit") || exit 1
        # A new explicit mask during the transaction always takes precedence.
        case "$current" in masked|masked-runtime) continue;; esac
        case "$enabled" in
            enabled) /usr/bin/systemctl --no-reload enable "$unit";;
            enabled-runtime) /usr/bin/systemctl --no-reload enable --runtime "$unit";;
            masked) /usr/bin/systemctl --no-reload mask "$unit";;
            masked-runtime) /usr/bin/systemctl --no-reload mask --runtime "$unit";;
            disabled|static|indirect) :;;
        esac
        case "$enabled" in masked|masked-runtime) continue;; esac
        [ "$active" != active ] || /usr/bin/systemctl start "$unit" || exit 1
    done
    /usr/bin/rm -- "$record"
    /usr/bin/rmdir -- "$state_dir"
    ;;
*) exit 1;;
esac
# UKE_CONTROL_CHARGE_SAVE_END
) || exit $?
(
:
# UKE_CONTROL_SPEAKER_SAVE_BEGIN
if [ -x /usr/libexec/uke-control/rpm-unit-migration ] && /usr/libexec/uke-control/rpm-unit-migration supports speaker >/dev/null 2>&1; then
    /usr/libexec/uke-control/rpm-unit-migration save speaker
    exit $?
fi
phase=save
# SPDX-License-Identifier: MIT
# Embedded in RPM pre/posttrans, with phase assigned by the recipe.
# No private calibration, audio command, unit trigger or background process.
set -eu
set -f
export LC_ALL=C
state_dir=/run/uke-control-speaker-migration
template=uke-speaker-provision@.service
trap 'result=$?; if [ "$result" != 0 ]; then printf "%%s\n" "Uke speaker ownership migration refused; inspect the retained transaction record before retrying." >&2; fi' EXIT
[ "$(/usr/bin/id -u)" = 0 ] || exit 1
[ -d /run/systemd/system ] || exit 0

valid_enabled() {
    case "$1" in enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime) return 0;; *) return 1;; esac
}
valid_unit() {
    printf '%%s\n' "$1" | /usr/bin/grep -Eq '^uke-speaker-provision@controlC[0-9]{1,3}[.]service$'
}
enabled_state() {
    value=$(/usr/bin/systemctl is-enabled "$1" 2>/dev/null) || :
    valid_enabled "$value" || return 1
    printf '%%s\n' "$value"
}
restore_enabled() {
    unit=$1; enabled=$2
    case "$enabled" in
        enabled) /usr/bin/systemctl --no-reload enable "$unit";;
        enabled-runtime) /usr/bin/systemctl --no-reload enable --runtime "$unit";;
        masked|masked-runtime)
            # Removal must not silently unmask a user's explicit preference.
            [ "$(enabled_state "$unit")" = "$enabled" ];;
        disabled|static|indirect) :;;
        *) return 1;;
    esac
}

case "$phase" in
save)
    old=$(/usr/bin/rpm -q --qf '%%{NAME}' uke-speaker-runtime 2>/dev/null) || exit 0
    [ "$old" = uke-speaker-runtime ] || exit 0
    [ ! -e "$state_dir" ] && [ ! -L "$state_dir" ] || exit 1
    template_state=$(enabled_state "$template") || exit 1
    # Read and validate all states before creating a transaction record.
    rows=$(/usr/bin/systemctl list-units --all --type=service --no-legend --plain 'uke-speaker-provision@*.service') || exit 1
    snapshot=''
    count=0
    for unit in $(printf '%%s\n' "$rows" | /usr/bin/awk 'NF {print $1}'); do
        valid_unit "$unit" || exit 1
        count=$((count+1)); [ "$count" -le 16 ] || exit 1
        enabled=$(enabled_state "$unit") || exit 1
        active=$(/usr/bin/systemctl show --property=ActiveState --value "$unit") || exit 1
        case "$active" in active|inactive|failed) :;; *) exit 1;; esac
        if [ "$active" = active ]; then
            case "$template_state:$enabled" in *masked*) exit 1;; esac
        fi
        snapshot="$snapshot$unit $active $enabled
"
    done
    /usr/bin/install -d -m700 "$state_dir"
    [ "$(/usr/bin/stat -c '%%u:%%g:%%a' "$state_dir")" = 0:0:700 ] || exit 1
    temporary=$(/usr/bin/mktemp "$state_dir/.units.XXXXXX") || exit 1
    (umask 077; printf 'V1 %%s %%s\n%%s' "$template_state" "$(/usr/bin/date +%%s)" "$snapshot" > "$temporary")
    /usr/bin/chmod 600 "$temporary"
    /usr/bin/mv -T "$temporary" "$state_dir/units"
    ;;
restore)
    [ -e "$state_dir" ] || { [ ! -L "$state_dir" ] && exit 0; exit 1; }
    [ -d "$state_dir" ] && [ ! -L "$state_dir" ] || exit 1
    [ "$(/usr/bin/stat -c '%%u:%%g:%%a' "$state_dir")" = 0:0:700 ] || exit 1
    record=$state_dir/units
    [ -f "$record" ] && [ ! -L "$record" ] || exit 1
    [ "$(/usr/bin/stat -c '%%u:%%g:%%a:%%h' "$record")" = 0:0:600:1 ] || exit 1
    [ "$(/usr/bin/stat -c %%s "$record")" -le 4096 ] || exit 1
    # Validate the complete record before any systemd mutation. No eval/source.
    /usr/bin/awk '
      NR==1 {if(NF!=3 || $1!="V1" || $2!~/^(enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime)$/ || $3!~/^[1-9][0-9]{0,15}$/)bad=1;next}
      {if(NF!=3 || $1!~/^uke-speaker-provision@controlC[0-9]{1,3}[.]service$/ || seen[$1]++ || $2!~/^(active|inactive|failed)$/ || $3!~/^(enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime)$/ || ($2=="active" && $3~/masked/))bad=1}
      END{if(NR<1 || NR>17)bad=1;exit bad}' "$record" || exit 1
    IFS=' ' read -r version template_state timestamp < "$record"
    now=$(/usr/bin/date +%%s)
    [ "$timestamp" -le "$now" ] && [ "$((now-timestamp))" -le 3600 ] || exit 1
    if [ "$template_state" = masked ] || [ "$template_state" = masked-runtime ]; then
        ! /usr/bin/grep -Eq '^[^ ]+ active ' "$record" || exit 1
    fi
    /usr/bin/systemctl daemon-reload
    restore_enabled "$template" "$template_state" || exit 1
    # The service's native --ensure-loaded takes the authenticated control lock
    # and returns without private-source reads/writes in healthy staged states.
    /usr/bin/tail -n +2 "$record" | while IFS=' ' read -r unit active enabled; do
        restore_enabled "$unit" "$enabled" || exit 1
        case "$enabled" in masked|masked-runtime) continue;; esac
        [ "$active" != active ] || /usr/bin/systemctl start "$unit" || exit 1
    done
    /usr/bin/rm -- "$record"
    /usr/bin/rmdir -- "$state_dir"
    ;;
*) exit 1;;
esac
# UKE_CONTROL_SPEAKER_SAVE_END
) || exit $?
(
:
# UKE_CONTROL_TRANSFER_SAVE_BEGIN
if [ -x /usr/libexec/uke-control/rpm-unit-migration ] && /usr/libexec/uke-control/rpm-unit-migration supports transfer >/dev/null 2>&1; then
    /usr/libexec/uke-control/rpm-unit-migration save transfer
    exit $?
fi
if rpm -q uke-boot-integration >/dev/null 2>&1 || rpm -q uke-kernel-update >/dev/null 2>&1 || rpm -q uke-installation-profile >/dev/null 2>&1; then
 state=/run/uke-control-package-migration
 test ! -L "$state" && test ! -e "$state/units" || exit 1
 install -d -m700 "$state"
 : > "$state/units"
 chmod 600 "$state/units"
 for unit in uke-root-grow.service uke-rtc-sync.service uke-rtc-sync.timer uke-touchscreen.service uke-userdata-accept.service ; do
  enabled=$(systemctl is-enabled "$unit" 2>/dev/null) || :
  active=$(systemctl is-active "$unit" 2>/dev/null) || :
  case $enabled in enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime) ;; not-found|'') continue;; *) exit 1;; esac
  case $active in active|inactive|failed|activating|deactivating) ;; *) exit 1;; esac
  printf '%%s\t%%s\t%%s\n' "$unit" "$enabled" "$active" >> "$state/units"
 done
fi
# UKE_CONTROL_TRANSFER_SAVE_END
) || exit $?
(
:
# Stop the previous root worker while its matching cleanup executable still exists.
/usr/bin/systemctl stop uke-control-flashlight.service >/dev/null 2>&1 || :

) || exit $?
(
:
(
# UKE_CONTROL_LEGACY_BLUETOOTH_SAVE_BEGIN
if [ -x /usr/libexec/uke-control/rpm-unit-migration ] && /usr/libexec/uke-control/rpm-unit-migration supports legacy-bluetooth >/dev/null 2>&1; then
    /usr/libexec/uke-control/rpm-unit-migration save legacy-bluetooth
    exit $?
fi
old=uke-bluetooth; new=uke-boot-integration; unit=uke-bluetooth-address.service; phase=save
# POSIX shell fragment embedded only in RPM migration scriptlets.
# Restore the admitted state; never enable a previously disabled hardware path.
case "$phase" in
save)
    [ -d /run/systemd/system ] || exit 0
    test "$(rpm -q --qf '%%{NAME}' "$old" 2>/dev/null)" = "$old" || exit 0
    state=/run/uke-rpm-migration
    [ ! -L "$state" ] && [ ! -L "$state/$new" ] || exit 1
    install -d -m700 "$state"
    enabled=$(systemctl is-enabled "$unit" 2>/dev/null) || :
    active=$(systemctl is-active "$unit" 2>/dev/null) || :
    case "$enabled" in enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime) ;; *) exit 1;; esac
    case "$active" in active|inactive|failed|activating|deactivating) ;; *) exit 1;; esac
    (umask 077; printf '%%s\n%%s\n' "$enabled" "$active" >"$state/$new")
    ;;
restore)
    if [ "$new" = uke-iio-sensor-proxy ]; then
        if /usr/bin/selinuxenabled; then
            /usr/bin/semodule -i /usr/share/selinux/packages/uke-ssc.cil || exit 1
        else
            /usr/bin/semodule -n -s targeted -i /usr/share/selinux/packages/uke-ssc.cil || exit 1
        fi
    fi
    state=/run/uke-rpm-migration
    [ -f "$state/$new" ] && [ ! -L "$state" ] && [ ! -L "$state/$new" ] || exit 0
    enabled=$(sed -n '1p' "$state/$new")
    active=$(sed -n '2p' "$state/$new")
    current=$(systemctl is-enabled "$unit" 2>/dev/null) || :
    case "$current" in masked|masked-runtime) unlink "$state/$new"; exit 0;; esac
    systemctl daemon-reload || exit 1
    case "$enabled" in
        enabled) systemctl enable "$unit" || exit 1;;
        enabled-runtime) systemctl enable --runtime "$unit" || exit 1;;
        masked|masked-runtime) unlink "$state/$new"; exit 0;;
    esac
    if [ "$active" = active ]; then systemctl start "$unit" || exit 1; fi
    unlink "$state/$new"
    ;;
*) exit 1;;
esac
# UKE_CONTROL_LEGACY_BLUETOOTH_SAVE_END
) || exit 1
(
# UKE_CONTROL_LEGACY_TOUCHSCREEN_SAVE_BEGIN
if [ -x /usr/libexec/uke-control/rpm-unit-migration ] && /usr/libexec/uke-control/rpm-unit-migration supports legacy-touchscreen >/dev/null 2>&1; then
    /usr/libexec/uke-control/rpm-unit-migration save legacy-touchscreen
    exit $?
fi
old=uke-touchscreen; new=uke-boot-integration-touch; unit=uke-touchscreen.service; phase=save
# POSIX shell fragment embedded only in RPM migration scriptlets.
# Restore the admitted state; never enable a previously disabled hardware path.
case "$phase" in
save)
    [ -d /run/systemd/system ] || exit 0
    test "$(rpm -q --qf '%%{NAME}' "$old" 2>/dev/null)" = "$old" || exit 0
    state=/run/uke-rpm-migration
    [ ! -L "$state" ] && [ ! -L "$state/$new" ] || exit 1
    install -d -m700 "$state"
    enabled=$(systemctl is-enabled "$unit" 2>/dev/null) || :
    active=$(systemctl is-active "$unit" 2>/dev/null) || :
    case "$enabled" in enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime) ;; *) exit 1;; esac
    case "$active" in active|inactive|failed|activating|deactivating) ;; *) exit 1;; esac
    (umask 077; printf '%%s\n%%s\n' "$enabled" "$active" >"$state/$new")
    ;;
restore)
    if [ "$new" = uke-iio-sensor-proxy ]; then
        if /usr/bin/selinuxenabled; then
            /usr/bin/semodule -i /usr/share/selinux/packages/uke-ssc.cil || exit 1
        else
            /usr/bin/semodule -n -s targeted -i /usr/share/selinux/packages/uke-ssc.cil || exit 1
        fi
    fi
    state=/run/uke-rpm-migration
    [ -f "$state/$new" ] && [ ! -L "$state" ] && [ ! -L "$state/$new" ] || exit 0
    enabled=$(sed -n '1p' "$state/$new")
    active=$(sed -n '2p' "$state/$new")
    current=$(systemctl is-enabled "$unit" 2>/dev/null) || :
    case "$current" in masked|masked-runtime) unlink "$state/$new"; exit 0;; esac
    systemctl daemon-reload || exit 1
    case "$enabled" in
        enabled) systemctl enable "$unit" || exit 1;;
        enabled-runtime) systemctl enable --runtime "$unit" || exit 1;;
        masked|masked-runtime) unlink "$state/$new"; exit 0;;
    esac
    if [ "$active" = active ]; then systemctl start "$unit" || exit 1; fi
    unlink "$state/$new"
    ;;
*) exit 1;;
esac
# UKE_CONTROL_LEGACY_TOUCHSCREEN_SAVE_END
) || exit 1

) || exit $?

(
# UKE_CONTROL_MOTION_SAVE_BEGIN
if [ -x /usr/libexec/uke-control/rpm-unit-migration ] && /usr/libexec/uke-control/rpm-unit-migration supports motion >/dev/null 2>&1; then
    /usr/libexec/uke-control/rpm-unit-migration save motion
    exit $?
fi
phase=save
# SPDX-License-Identifier: MIT
# Embedded package hooks. Only the owned, demand-activated Motion unit changes.
set -eu
export LC_ALL=C
state=/run/uke-control-motion-upgrade
unit=uke-control-motion.service
unit_file=/usr/lib/systemd/system/uke-control-motion.service
[ "$(/usr/bin/id -u)" = 0 ] || exit 1
[ -d /run/systemd/system ] || exit 0
valid_enabled() {
 case "$1" in enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime) return 0;;*) return 1;;esac
}
owned_unit() {
 [ -f "$unit_file" ] && [ ! -L "$unit_file" ] || return 1
 owners=$(/usr/bin/rpm -qf --qf '%%{NAME}\n' "$unit_file" 2>/dev/null) || return 1
 [ -n "$owners" ] || return 1
 while IFS= read -r owner;do [ "$owner" = uke-control ] || return 1;done <<OWNERS
$owners
OWNERS
}
read_record() {
 [ -d "$state" ] && [ ! -L "$state" ] &&
 [ "$(/usr/bin/stat -c '%%u:%%g:%%a' "$state")" = 0:0:700 ] || return 1
 [ -f "$state/unit" ] && [ ! -L "$state/unit" ] &&
 [ "$(/usr/bin/stat -c '%%u:%%g:%%a:%%h' "$state/unit")" = 0:0:600:1 ] || return 1
 [ "$(/usr/bin/find "$state" -mindepth 1 -maxdepth 1 | /usr/bin/wc -l)" = 1 ] || return 1
 [ "$(/usr/bin/wc -c < "$state/unit")" -le 256 ] &&
 [ "$(/usr/bin/wc -l < "$state/unit")" = 3 ] || return 1
 IFS=' ' read -r version saved extra < "$state/unit"
 [ "$version" = 1 ] && [ -z "$extra" ] || return 1
 case "$saved" in ''|*[!0-9]*) return 1;;esac
 [ "${#saved}" -le 10 ] || return 1
 now=$(/usr/bin/date +%%s) || return 1
 [ "$saved" -le "$now" ] && [ "$((now-saved))" -le 3600 ] || return 1
 enabled=$(/usr/bin/sed -n '2p' "$state/unit")
 active=$(/usr/bin/sed -n '3p' "$state/unit")
 valid_enabled "$enabled" || return 1
 case "$active" in active|inactive|failed) :;;*) return 1;;esac
}
clear_record() { /usr/bin/unlink "$state/unit" || return 1; /usr/bin/rmdir "$state" || return 1; }
refresh_manager() {
 /usr/bin/systemctl daemon-reload || return 1
 /usr/bin/busctl --system --timeout=5 call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig || return 1
}
case "$phase" in
 save-upgrade)
  case "${1-}" in ''|*[!0-9]*) exit 1;;esac
  if [ -e "$state" ] || [ -L "$state" ];then read_record || exit 1;exit 0;fi
  phase=save;;
 restore-upgrade)
  case "${1-}" in ''|*[!0-9]*) exit 1;;esac
  # A newer provider restores after its complete transaction, not here.
  if [ -e "$unit_file" ] || [ -L "$unit_file" ];then owned_unit || exit 1;exit 0;fi
  phase=restore;;
esac
case "$phase" in
 save)
  if [ -e "$state" ] || [ -L "$state" ];then exit 1;fi
  if [ ! -e "$unit_file" ] && [ ! -L "$unit_file" ];then exit 0;fi
  owned_unit || exit 1
  enabled=$(/usr/bin/systemctl is-enabled "$unit" 2>/dev/null) || :
  active=$(/usr/bin/systemctl is-active "$unit" 2>/dev/null) || :
  valid_enabled "$enabled" || exit 1
  case "$active" in active|inactive|failed) :;;*) exit 1;;esac
  /usr/bin/mkdir -m700 "$state" || exit 1
  captured=$(/usr/bin/date +%%s) || exit 1
  (umask 077;printf '1 %%s\n%%s\n%%s\n' "$captured" "$enabled" "$active" > "$state/unit") || exit 1
  read_record || exit 1
  # Stop while the outgoing executable and its recovery action still exist.
  if [ "$active" = active ];then /usr/bin/systemctl stop "$unit" || exit 1;fi
  ;;
 restore)
  has_record=no
  if [ -e "$state" ] || [ -L "$state" ];then read_record || exit 1;has_record=yes;fi
  if [ -e "$unit_file" ] || [ -L "$unit_file" ];then owned_unit || exit 1;fi
  # New installs also need the bus activation and policy configuration re-read.
  refresh_manager || exit 1
  if [ "$has_record" = no ];then exit 0;fi
  if [ ! -e "$unit_file" ] && [ ! -L "$unit_file" ];then clear_record || exit 1;exit 0;fi
  current=$(/usr/bin/systemctl is-enabled "$unit" 2>/dev/null) || :
  valid_enabled "$current" || exit 1
  case "$enabled:$current" in *masked*) clear_record || exit 1;exit 0;;esac
  if [ "$active" = active ];then
   running=$(/usr/bin/systemctl is-active "$unit" 2>/dev/null) || :
   case "$running" in
    active) :;;
    inactive|failed) /usr/bin/systemctl start "$unit" || exit 1;;
    *) exit 1;;
   esac
  fi
  clear_record || exit 1
  ;;
 *) exit 1;;
esac
# UKE_CONTROL_MOTION_SAVE_END
) || exit $?

%preun -n uke-control
%systemd_preun uke-face-unlock.socket
/usr/libexec/uke-control/motion-policy-erase-%{version} --stage-rpm-erase || exit $?
# UKE_USB_RECOVERY31_PREUN_BEGIN
%systemd_preun uke-usb-recovery.service
# UKE_USB_RECOVERY31_PREUN_END
# UKE_SETUP_CDC23_PREUN_BEGIN
%systemd_preun uke-control-setup-cdc.service uke-control-setup-console.service uke-control-setup-cdc-finish.service uke-control-setup-cdc-finish.path
# UKE_SETUP_CDC23_PREUN_END
(
# UKE_CONTROL_MOTION_PREUN_SAVE_BEGIN
if [ -x /usr/libexec/uke-control/rpm-unit-migration ] && /usr/libexec/uke-control/rpm-unit-migration supports motion >/dev/null 2>&1; then
    /usr/libexec/uke-control/rpm-unit-migration save-upgrade motion "$1"
    exit $?
fi
phase=save-upgrade
# SPDX-License-Identifier: MIT
# Embedded package hooks. Only the owned, demand-activated Motion unit changes.
set -eu
export LC_ALL=C
state=/run/uke-control-motion-upgrade
unit=uke-control-motion.service
unit_file=/usr/lib/systemd/system/uke-control-motion.service
[ "$(/usr/bin/id -u)" = 0 ] || exit 1
[ -d /run/systemd/system ] || exit 0
valid_enabled() {
 case "$1" in enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime) return 0;;*) return 1;;esac
}
owned_unit() {
 [ -f "$unit_file" ] && [ ! -L "$unit_file" ] || return 1
 owners=$(/usr/bin/rpm -qf --qf '%%{NAME}\n' "$unit_file" 2>/dev/null) || return 1
 [ -n "$owners" ] || return 1
 while IFS= read -r owner;do [ "$owner" = uke-control ] || return 1;done <<OWNERS
$owners
OWNERS
}
read_record() {
 [ -d "$state" ] && [ ! -L "$state" ] &&
 [ "$(/usr/bin/stat -c '%%u:%%g:%%a' "$state")" = 0:0:700 ] || return 1
 [ -f "$state/unit" ] && [ ! -L "$state/unit" ] &&
 [ "$(/usr/bin/stat -c '%%u:%%g:%%a:%%h' "$state/unit")" = 0:0:600:1 ] || return 1
 [ "$(/usr/bin/find "$state" -mindepth 1 -maxdepth 1 | /usr/bin/wc -l)" = 1 ] || return 1
 [ "$(/usr/bin/wc -c < "$state/unit")" -le 256 ] &&
 [ "$(/usr/bin/wc -l < "$state/unit")" = 3 ] || return 1
 IFS=' ' read -r version saved extra < "$state/unit"
 [ "$version" = 1 ] && [ -z "$extra" ] || return 1
 case "$saved" in ''|*[!0-9]*) return 1;;esac
 [ "${#saved}" -le 10 ] || return 1
 now=$(/usr/bin/date +%%s) || return 1
 [ "$saved" -le "$now" ] && [ "$((now-saved))" -le 3600 ] || return 1
 enabled=$(/usr/bin/sed -n '2p' "$state/unit")
 active=$(/usr/bin/sed -n '3p' "$state/unit")
 valid_enabled "$enabled" || return 1
 case "$active" in active|inactive|failed) :;;*) return 1;;esac
}
clear_record() { /usr/bin/unlink "$state/unit" || return 1; /usr/bin/rmdir "$state" || return 1; }
refresh_manager() {
 /usr/bin/systemctl daemon-reload || return 1
 /usr/bin/busctl --system --timeout=5 call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig || return 1
}
case "$phase" in
 save-upgrade)
  case "${1-}" in ''|*[!0-9]*) exit 1;;esac
  if [ -e "$state" ] || [ -L "$state" ];then read_record || exit 1;exit 0;fi
  phase=save;;
 restore-upgrade)
  case "${1-}" in ''|*[!0-9]*) exit 1;;esac
  # A newer provider restores after its complete transaction, not here.
  if [ -e "$unit_file" ] || [ -L "$unit_file" ];then owned_unit || exit 1;exit 0;fi
  phase=restore;;
esac
case "$phase" in
 save)
  if [ -e "$state" ] || [ -L "$state" ];then exit 1;fi
  if [ ! -e "$unit_file" ] && [ ! -L "$unit_file" ];then exit 0;fi
  owned_unit || exit 1
  enabled=$(/usr/bin/systemctl is-enabled "$unit" 2>/dev/null) || :
  active=$(/usr/bin/systemctl is-active "$unit" 2>/dev/null) || :
  valid_enabled "$enabled" || exit 1
  case "$active" in active|inactive|failed) :;;*) exit 1;;esac
  /usr/bin/mkdir -m700 "$state" || exit 1
  captured=$(/usr/bin/date +%%s) || exit 1
  (umask 077;printf '1 %%s\n%%s\n%%s\n' "$captured" "$enabled" "$active" > "$state/unit") || exit 1
  read_record || exit 1
  # Stop while the outgoing executable and its recovery action still exist.
  if [ "$active" = active ];then /usr/bin/systemctl stop "$unit" || exit 1;fi
  ;;
 restore)
  has_record=no
  if [ -e "$state" ] || [ -L "$state" ];then read_record || exit 1;has_record=yes;fi
  if [ -e "$unit_file" ] || [ -L "$unit_file" ];then owned_unit || exit 1;fi
  # New installs also need the bus activation and policy configuration re-read.
  refresh_manager || exit 1
  if [ "$has_record" = no ];then exit 0;fi
  if [ ! -e "$unit_file" ] && [ ! -L "$unit_file" ];then clear_record || exit 1;exit 0;fi
  current=$(/usr/bin/systemctl is-enabled "$unit" 2>/dev/null) || :
  valid_enabled "$current" || exit 1
  case "$enabled:$current" in *masked*) clear_record || exit 1;exit 0;;esac
  if [ "$active" = active ];then
   running=$(/usr/bin/systemctl is-active "$unit" 2>/dev/null) || :
   case "$running" in
    active) :;;
    inactive|failed) /usr/bin/systemctl start "$unit" || exit 1;;
    *) exit 1;;
   esac
  fi
  clear_record || exit 1
  ;;
 *) exit 1;;
esac
# UKE_CONTROL_MOTION_PREUN_SAVE_END
) || exit $?
(
# UKE_CONTROL_POGO_PREUN_SAVE_BEGIN
if [ -x /usr/libexec/uke-control/rpm-unit-migration ] && /usr/libexec/uke-control/rpm-unit-migration supports pogo >/dev/null 2>&1; then
    /usr/libexec/uke-control/rpm-unit-migration save-upgrade pogo "$1"
    exit $?
fi
phase=save-upgrade
# SPDX-License-Identifier: MIT
# Embedded in Control RPM pre/posttrans. No hardware or TEE operation.
set -eu
export LC_ALL=C
state_dir=/run/uke-control-pogo-migration
[ "$(/usr/bin/id -u)" = 0 ] || exit 1
[ -d /run/systemd/system ] || exit 0
valid_enabled() {
 case "$1" in enabled|enabled-runtime|disabled|static|indirect|masked|masked-runtime) return 0;; *) return 1;; esac
}
valid_active() {
 case "$1" in active|inactive|failed|activating|deactivating|reloading) return 0;; *) return 1;; esac
}
control() {
 scope=$1;shift
 case "$scope" in
  system) /usr/bin/systemctl "$@" uke-pogo-auth.service;;
  user-*) session_uid=${scope#user-};case "$session_uid" in ''|*[!0-9]*) return 1;;esac
   /usr/bin/systemctl --user --machine="$session_uid@.host" "$@" uke-pogo-desktop.service;;
  *) return 1;;
 esac
}
private_directory() {
 [ -d "$state_dir" ] && [ ! -L "$state_dir" ] &&
 [ "$(/usr/bin/stat -c %%u "$state_dir")" = 0 ] &&
 [ "$(/usr/bin/stat -c %%a "$state_dir")" = 700 ]
}
snapshot() {
 target=$1
 enabled=$(control "$target" is-enabled 2>/dev/null) || :
 active=$(control "$target" is-active 2>/dev/null) || :
 valid_enabled "$enabled" && valid_active "$active" || return 1
 (umask 077;printf '%%s\n%%s\n' "$enabled" "$active" > "$state_dir/$target")
}
known_owner() {
 owners=$(/usr/bin/rpm -qf --qf '%%{NAME}\n' "$1" 2>/dev/null) || return 1
 [ -n "$owners" ] || return 1
 while IFS= read -r owner;do
  case "$owner" in "$2"|uke-control) :;; *) return 1;;esac
 done <<OWNERS
$owners
OWNERS
}
case "$phase" in
 save-upgrade|restore-upgrade)
  case "${1-}" in ''|*[!0-9]*) exit 1;;esac
  [ "$1" -gt 0 ] || exit 0
  if [ "$phase" = save-upgrade ];then
   if [ -e "$state_dir" ] || [ -L "$state_dir" ];then
    private_directory && [ -f "$state_dir/complete" ] && [ ! -L "$state_dir/complete" ] &&
     [ "$(/usr/bin/cat "$state_dir/complete")" = 1 ] || exit 1
    # A newer provider's pre already captured the pre-transaction preference.
    exit 0
   fi
   phase=save
  else phase=restore;fi
 ;;
esac
case "$phase" in
 save)
  auth=no;desktop=no
  if known_owner /usr/libexec/uke-pogo-auth uke-pogo-auth;then auth=yes;fi
  if known_owner /usr/libexec/uke-pogo-desktop uke-pogo-desktop;then desktop=yes;fi
  [ "$auth" = yes ] || [ "$desktop" = yes ] || exit 0
  [ ! -e "$state_dir" ] && [ ! -L "$state_dir" ] || exit 1
  /usr/bin/mkdir -m700 "$state_dir"
  [ "$auth" != yes ] || snapshot system
  if [ "$desktop" = yes ];then
   for session_dir in /run/user/*;do
    [ -d "$session_dir" ] && [ ! -L "$session_dir" ] && [ -S "$session_dir/bus" ] || continue
    session_uid=${session_dir##*/};case "$session_uid" in ''|*[!0-9]*) continue;;esac
    snapshot "user-$session_uid"
   done
  fi
  (umask 077;printf '1\n' > "$state_dir/complete")
  ;;
 restore)
  [ -e "$state_dir" ] || [ -L "$state_dir" ] || exit 0
  private_directory || exit 1
  [ -f "$state_dir/complete" ] && [ ! -L "$state_dir/complete" ] &&
   [ "$(/usr/bin/cat "$state_dir/complete")" = 1 ] || exit 1
  /usr/bin/systemctl daemon-reload || exit 1
  for entry in "$state_dir"/*;do
   [ "$entry" != "$state_dir/complete" ] || continue
   [ -f "$entry" ] && [ ! -L "$entry" ] && [ "$(/usr/bin/stat -c %%u "$entry")" = 0 ] &&
    [ "$(/usr/bin/stat -c %%a "$entry")" = 600 ] || exit 1
   target=${entry##*/}
   case "$target" in
    system) ;;
    user-*) session_uid=${target#user-};case "$session_uid" in ''|*[!0-9]*) exit 1;;esac
     # A session which logged out cannot be restarted by a package transaction.
     [ -S "/run/user/$session_uid/bus" ] || { /usr/bin/unlink "$entry";continue; }
     /usr/bin/systemctl --user --machine="$session_uid@.host" daemon-reload || exit 1;;
    *) exit 1;;
   esac
   [ "$(/usr/bin/wc -l < "$entry")" = 2 ] || exit 1
   enabled=$(/usr/bin/sed -n '1p' "$entry")
   active=$(/usr/bin/sed -n '2p' "$entry")
   valid_enabled "$enabled" && valid_active "$active" || exit 1
   current=$(control "$target" is-enabled 2>/dev/null) || :
   valid_enabled "$current" || exit 1
   case "$enabled:$current" in *masked*) /usr/bin/unlink "$entry";continue;;esac
   case "$enabled" in
    enabled) control "$target" enable || exit 1;;
    enabled-runtime) control "$target" enable --runtime || exit 1;;
   esac
   case "$active" in active|activating|reloading)
    running=$(control "$target" is-active 2>/dev/null) || :
    case "$running" in
     active|activating|reloading) control "$target" try-restart || exit 1;;
     inactive|failed) control "$target" start || exit 1;;
     deactivating) :;;
     *) exit 1;;
    esac
   ;;esac
   /usr/bin/unlink "$entry"
  done
  /usr/bin/unlink "$state_dir/complete"
  /usr/bin/rmdir "$state_dir"
  ;;
 *) exit 1;;
esac
# UKE_CONTROL_POGO_PREUN_SAVE_END
) || exit $?
%systemd_preun uke-pogo-auth.service
%systemd_user_preun uke-pogo-desktop.service
%systemd_preun uke-ssc-cache.service uke-ssc-root.service uke-ssc-sensors.service
%systemd_preun uke-adaptive-display.target
%systemd_preun uke-battery.service
%systemd_preun uke-charge-control.service uke-charge-automatic.service uke-charge-protection.service uke-charge-night.service uke-mi-fc2.service
%systemd_preun uke-speaker-provision@.service
(
:

 
if [ $1 -eq 0 ] && [ -x "/usr/lib/systemd/systemd-update-helper" ]; then 
    # Package removal, not upgrade 
    /usr/lib/systemd/systemd-update-helper remove-system-units uke-control-rgb.service || : 
fi 


 
if [ $1 -eq 0 ] && [ -x "/usr/lib/systemd/systemd-update-helper" ]; then 
    # Package removal, not upgrade 
    /usr/lib/systemd/systemd-update-helper remove-system-units uke-control.service uke-control-wake.service uke-control-cdc.service uke-control-flashlight.service || : 
fi 

if [ "$1" = 0 ]; then /usr/libexec/uke-control/torch-access --remove || exit 1; fi

 
if [ $1 -eq 0 ] && [ -x "/usr/lib/systemd/systemd-update-helper" ]; then 
    # Package removal, not upgrade 
    /usr/lib/systemd/systemd-update-helper remove-user-units uke-control-moisture-notify.service || : 
fi 

) || exit $?
(
:
if [ "$1" -eq 0 ] && [ -d /run/systemd/system ]; then
    systemctl stop uke-shutdown-trace.service || :
fi

 
if [ $1 -eq 0 ] && [ -x "/usr/lib/systemd/systemd-update-helper" ]; then 
    # Package removal, not upgrade 
    /usr/lib/systemd/systemd-update-helper remove-system-units uke-touchscreen.service || : 
fi 


) || exit $?
(
:

 
if [ $1 -eq 0 ] && [ -x "/usr/lib/systemd/systemd-update-helper" ]; then 
    # Package removal, not upgrade 
    /usr/lib/systemd/systemd-update-helper remove-system-units uke-userdata-accept.service || : 
fi 


) || exit $?
(
:

 
if [ $1 -eq 0 ] && [ -x "/usr/lib/systemd/systemd-update-helper" ]; then 
    # Package removal, not upgrade 
    /usr/lib/systemd/systemd-update-helper remove-system-units uke-root-grow.service uke-rtc-sync.service uke-rtc-sync.timer || : 
fi 

# Retire only our generated policy, including when downgrading to an older classifier.
if [ "$(readlink /etc/tmpfiles.d/journal-nocow.conf 2>/dev/null)" = '/usr/share/senemos/boot/uke/journal-nocow-disabled.conf' ]; then
    rm -f /etc/tmpfiles.d/journal-nocow.conf
fi

) || exit $?

%transfiletriggerin -n uke-control -- /usr/lib/senemos
(
:
if [ -d /run/systemd/system ] && [ -r /sys/firmware/devicetree/base/compatible ]; then
    if ! /usr/bin/uke-kernel-update auto; then
        echo 'Uke automatic boot update refused; inspect the reported cause before rebooting.' >&2
        exit 1
    fi
fi
) || exit $?

%transfiletriggerin -n uke-control -- /usr/lib/firmware/qcom/uke/sensors /usr/share/uke-sensors /usr/libexec/uke-ssc-cache
# UKE_CONTROL_SSC_REFRESH_BEGIN
if [ -d /run/systemd/system ] && [ -r /sys/firmware/devicetree/base/compatible ] &&
   grep -zFxq xiaomi,uke /sys/firmware/devicetree/base/compatible &&
   systemctl -q is-active uke-ssc-root.service;then
 adaptive_active=no
 if systemctl -q is-active uke-adaptive-display.target;then adaptive_active=yes;fi
 systemctl daemon-reload
 if systemctl try-restart uke-ssc-cache.service uke-ssc-root.service uke-ssc-sensors.service iio-sensor-proxy.service;then
  if [ "$adaptive_active" = yes ];then
   adaptive_mode=$(systemctl is-enabled uke-adaptive-display.target 2>/dev/null) || :
   case "$adaptive_mode" in masked|masked-runtime) :;;*) systemctl start uke-adaptive-display.target;;esac
  fi
 else
  echo 'Uke SSC cache refresh refused; inspect the service result before accepting the new sensor runtime.' >&2
 fi
fi
# UKE_CONTROL_SSC_REFRESH_END

# Capture before RPM replaces policy.kern; initial installation uses live policy.
%transfiletriggerun -n uke-control -P 2000000 -- /var/lib/selinux/targeted/active/modules/100 /var/lib/selinux/minimum/active/modules/100 /var/lib/selinux/mls/active/modules/100
if [ -x /usr/libexec/uke-control/selinux-kernel-abi ]; then /usr/libexec/uke-control/selinux-kernel-abi capture || exit $?; fi

# Stage before the original policy package runs its standard scriptlets.
%filetriggerin -n uke-control -P 2000000 -- /var/lib/selinux/targeted/active/modules/100 /var/lib/selinux/minimum/active/modules/100 /var/lib/selinux/mls/active/modules/100 /usr/libexec/uke-control/selinux-kernel-abi
if [ -x /usr/libexec/uke-control/selinux-kernel-abi ]; then /usr/libexec/uke-control/selinux-kernel-abi stage || exit $?; fi

# Rebuild after all policy producers and load only the selected live profile.
%transfiletriggerin -n uke-control -P 90000 -- /var/lib/selinux/targeted/active/modules/100 /var/lib/selinux/minimum/active/modules/100 /var/lib/selinux/mls/active/modules/100 /usr/share/selinux/packages /usr/libexec/uke-control/selinux-kernel-abi
if [ -x /usr/libexec/uke-control/selinux-kernel-abi ]; then /usr/libexec/uke-control/selinux-kernel-abi finish || exit $?; fi

%filetriggerun -n uke-control -P 2000000 -- /usr/bin/waydroid /usr/share/selinux/targeted/waydroid.pp
if [ "$2" -eq 0 ]; then %{_libexecdir}/uke-control/waydroid-policy-refresh remove || exit $?; fi

%transfiletriggerin -n uke-control -P 85000 -- /usr/bin/waydroid /usr/share/selinux/targeted/waydroid.pp /usr/libexec/uke-control/waydroid-policy-refresh
%{_libexecdir}/uke-control/waydroid-policy-refresh || exit $?

%postuntrans -n uke-control
if [ ! -f %{_datadir}/selinux/packages/uke_waydroid_binder.cil ] && [ -x /usr/bin/semodule ]; then
    modules=$(/usr/bin/semodule --list-modules=full) || exit $?
    if printf "%%s\n" "$modules" | awk '$1 == 400 && $2 == "uke_waydroid_binder" { found=1 } END { exit !found }'; then
        /usr/bin/semodule -X 400 -r uke_waydroid_binder || exit $?
    fi
fi

%files -f %{_builddir}/media-runtime/rpm-files
%{_libexecdir}/uke-control/face-unlock
%{_pam_moduledir}/pam_uke_face_unlock.so
%{_prefix}/lib/pam.d/kde-face
%{_unitdir}/uke-face-unlock.socket
%{_unitdir}/uke-face-unlock@.service
%{_unitdir}-preset/80-uke-face-unlock.preset
%{_tmpfilesdir}/uke-face-unlock.conf
%{_datadir}/polkit-1/actions/org.senemos.uke.face-unlock.policy
%attr(0700,root,root) %dir %{_sharedstatedir}/uke-face-unlock
%{_datadir}/uke-control/face-unlock
%license %{_licensedir}/uke-control/face-unlock
%doc %{_docdir}/uke-control/FACE-UNLOCK.md
%{_libexecdir}/uke-control/uke-mi-fc2-launch
%{_libexecdir}/uke-control/uke-mi-fc2-fuse
%{_unitdir}/uke-mi-fc2.service
%{_udevrulesdir}/76-uke-mi-fc2.rules
%{_bindir}/uke-shader-cache
%license %{_licensedir}/uke-shader-cache/LICENSE
%doc %{_docdir}/uke-shader-cache/SHADER-CACHE.md
%{_bindir}/uke-kwin-fallback
%{_bindir}/uke-fex-vulkan
%dir %{_datadir}/uke-control/compat
%{_datadir}/uke-control/compat/fex-native-vulkan.json
%doc %{_docdir}/uke-control/fex-vulkan.md
%{_datadir}/wireplumber/scripts/uke-playback-fallback.lua
%{_datadir}/wireplumber/wireplumber.conf.d/97-uke-playback-fallback.conf
%doc %{_docdir}/uke-control/audio-fallback.md
%{_bindir}/uke-zram-recompress
%doc %{_docdir}/uke-control/zram-recompression.md
%{_bindir}/uke-damon-cold
%doc %{_docdir}/uke-control/damon-cold.md
%{_bindir}/uke-psi-background
%doc %{_docdir}/uke-control/psi-background.md
%{_bindir}/uke-local-ai
%doc %{_docdir}/uke-control/local-ai.md
%{_bindir}/uke-userspace-rollback
%doc %{_docdir}/uke-control/userspace-rollback.md
%{_bindir}/uke-krdp-share
%doc %{_docdir}/uke-control/krdp-share.md
%doc %{_docdir}/uke-control/ethernet-autosuspend.md
%{_libexecdir}/uke-control/uke-content-refresh
%{_libexecdir}/uke-control/uke-iris-record
%{_datadir}/kwin/effects/uke-o82-resolution-continuity/
%{_libexecdir}/uke-control/display-dock
%{_userunitdir}/uke-control-display-dock.service
%{_userunitdir}/graphical-session.target.wants/uke-control-display-dock.service
%{_libexecdir}/uke-control/boot-notify
%{_userunitdir}/uke-boot-notify.service
%{_userunitdir}/uke-boot-notify.path
%{_userunitdir}/graphical-session.target.wants/uke-boot-notify.service
%{_userunitdir}/graphical-session.target.wants/uke-boot-notify.path
%{_unitdir}/uke-userdata-fallback.service.d/50-uke-boot-notify.conf
%{_datadir}/polkit-1/actions/org.senemos.uke.kernel-notification.policy
%dir %attr(0755,root,root) %{_sharedstatedir}/senemos/kernel-notifications
# UKE_UKECTL29_FILES_BEGIN
/usr/libexec/uke-control/ukectl
/usr/lib/systemd/system/ukectl.service
# UKE_UKECTL29_FILES_END
# UKE_SWAP_READY28_FILES_BEGIN
%{_docdir}/uke-control/swap-ready28/
/usr/lib/systemd/system/uke-swap-ready.service
/usr/lib/systemd/system/uke-swap-ready.service.d/40-uke-swap-ready.conf
/usr/lib/systemd/system/uke-control.service.d/40-uke-swap-startup.conf
/usr/lib/systemd/system/systemd-user-sessions.service.d/40-uke-swap-before-session.conf
# UKE_SWAP_READY28_FILES_END
# UKE_FACTORY_INPUTS27_FILES_BEGIN
%{_docdir}/uke-control/factory-inputs27/
# UKE_FACTORY_INPUTS27_FILES_END
# UKE_BOOT_STARTUP26_FILES_BEGIN
%{_docdir}/uke-control/startup26/
# UKE_BOOT_STARTUP26_FILES_END
# UKE_SUPER_SWAP25_FILES_BEGIN
/usr/libexec/uke-control/super-swap/
%{_docdir}/uke-control/LOGICAL-SWAP.md
%{_docdir}/uke-control/super-swap-results.txt
%{_docdir}/uke-control/setup-cdc-results.txt
# UKE_SUPER_SWAP25_FILES_END
# UKE_SUPER_BOOT24_FILES_BEGIN
%{_docdir}/uke-control/SUPER-ROOT-BOOT.md
%{_docdir}/uke-control/super-boot-native-results.txt
# UKE_SUPER_BOOT24_FILES_END
# UKE_SETUP_CDC23_FILES_BEGIN
/usr/lib/systemd/system/uke-control-setup-cdc.service
/usr/lib/systemd/system/uke-control-setup-console.service
/usr/lib/systemd/system/uke-control-setup-cdc-finish.service
/usr/lib/systemd/system/uke-control-setup-cdc-finish.path
/usr/lib/udev/rules.d/91-uke-control-setup-cdc.rules
/usr/lib/systemd/system-preset/81-uke-control-setup-cdc.preset
# UKE_SETUP_CDC23_FILES_END
/usr/libexec/uke-control/motion
/usr/libexec/uke-control/motion-policy
/usr/libexec/uke-control/motion-policy-erase-%{version}
/usr/share/selinux/packages/uke_control_motion.cil
/usr/lib/systemd/system/uke-control-motion.service
/usr/share/dbus-1/system-services/org.senemos.Uke.Motion1.service
/usr/share/dbus-1/system.d/org.senemos.Uke.Motion1.conf
/usr/share/polkit-1/actions/org.senemos.uke.motion.policy
%doc %{_docdir}/uke-control/MOTION1.md
/usr/libexec/uke-control/rpm-unit-migration
/usr/libexec/uke-control/selinux-kernel-abi
%doc %{_docdir}/uke-control/SELINUX-ORIGINAL.md
%doc %{_docdir}/uke-control/CLOSED-COVER-HEALTH.md
/usr/libexec/uke-pogo-auth
/usr/libexec/uke-pogo-desktop
/usr/lib/systemd/system/uke-pogo-auth.service
/usr/lib/systemd/system/uke-pogo-auth.service.d/pogo-attachment.conf
/usr/lib/systemd/user/uke-pogo-desktop.service
/usr/lib/udev/rules.d/70-uke-pogo.rules
/etc/xdg/autostart/uke-pogo-desktop.desktop
%license %{_licensedir}/%{name}/pogo
%doc %{_docdir}/%{name}/POGO-AUTH.md
%doc %{_docdir}/%{name}/POGO-DESKTOP.md
%doc %{_docdir}/%{name}/POGO-INTEGRATION.md
%doc %{_docdir}/%{name}/FASTRPC-PROVIDER.md
%dir /usr/share/uke-control
/usr/share/uke-control/fastrpc-root
/usr/lib/systemd/system/run-uke*.mount
/usr/libexec/uke-ssc-cache
/usr/libexec/uke-control/fastrpc-session
%dir /usr/lib64/uke-control
/usr/lib64/uke-control/libuke-fastrpc-notify.so
/usr/lib/systemd/system/uke-ssc-cache.service
/usr/lib/systemd/system/uke-ssc-root.service
/usr/lib/systemd/system/uke-ssc-sensors.service
/usr/lib/systemd/system/iio-sensor-proxy.service.d/uke-ssc.conf
/usr/lib/udev/rules.d/70-uke-ssc.rules
%dir /usr/share/licenses/uke-ssc-fileservice
%license /usr/share/licenses/uke-ssc-fileservice/COPYING
/usr/lib64/qt6/plugins/ksystemstats/libuke_adreno.so
/usr/share/plasma-systemmonitor/adreno.page
%config(noreplace) /etc/xdg/powerdevilrc
%config(noreplace) /etc/xdg/kwinoutputconfig.json
%config(noreplace) /etc/udev/rules.d/60-block-scheduler.rules
/usr/lib/systemd/system/uke-adaptive-display.target
/usr/lib/systemd/system-preset/80-uke-adaptive-display.preset
/usr/lib/udev/rules.d/71-uke-tablet-mode.rules
/usr/lib/udev/rules.d/61-uke-display-ddc.rules
/usr/libexec/senemos-uke/uke-ddc-config
/usr/lib/systemd/user/plasma-powerdevil.service.d/60-uke-display-ddc.conf
/usr/lib/systemd/sleep.conf.d/30-uke-s2idle.conf
/usr/lib/tmpfiles.d/uke-suspend.conf
%dir /usr/share/doc/uke-adaptive-display
%doc /usr/share/doc/uke-adaptive-display/*
%dir /usr/share/licenses/uke-adaptive-display
%license /usr/share/licenses/uke-adaptive-display/LICENSE
%doc ADAPTIVE-SERVICES.md
%{_bindir}/uke-battery
%{_libexecdir}/uke-offline-charge
%{_prefix}/lib/systemd/system-generators/uke-offline-target-generator
%{_unitdir}/uke-battery.service
%{_unitdir}/uke-offline-charge.service
%{_unitdir}/uke-offline-charge.target
%{_presetdir}/90-uke-battery.preset
%{_sysusersdir}/uke-battery.conf
%{_datadir}/dbus-1/system.d/org.senemos.Uke.Battery1.conf
%{_datadir}/dbus-1/system-services/org.senemos.Uke.Battery1.service
%{_datadir}/uke-battery/battery-profile.json
%{_datadir}/uke-battery/model-profile.json
%dir %{_docdir}/uke-battery-observer
%doc %{_docdir}/uke-battery-observer/*
%dir %{_docdir}/uke-offline-charge
%doc %{_docdir}/uke-offline-charge/*
%dir %{_licensedir}/uke-battery-observer
%license %{_licensedir}/uke-battery-observer/LICENSE
%dir %{_licensedir}/uke-offline-charge
%license %{_licensedir}/uke-offline-charge/LICENSE
%doc BATTERY-SERVICES.md
%doc CHARGE-WAIT.md
%{_libexecdir}/uke-charge-control
%{_datadir}/uke-battery/protection-readiness.json
%{_unitdir}/uke-charge-control.service
%{_unitdir}/uke-charge-automatic.service
%{_unitdir}/uke-charge-protection.service
%{_unitdir}/uke-charge-protection-coldplug.service
%{_unitdir}/uke-charge-night.service
%{_udevrulesdir}/80-uke-charge-protection.rules
%{_libexecdir}/uke-control-audio-reprobe
%{_userunitdir}/uke-control-audio-reprobe.service
%{_userunitdir}/uke-control-audio-reprobe.timer
%{_userunitdir}/graphical-session.target.wants/uke-control-audio-reprobe.timer
%{_tmpfilesdir}/uke-systemd-hostname-label.conf
%{_unitdir}/bluetooth.service.d/60-uke-config-directory-mode.conf
%{_presetdir}/91-uke-charge-control.preset
%config(noreplace) %{_sysconfdir}/uke-battery/control-profile.json
%config(noreplace) %{_sysconfdir}/UPower/UPower.conf.d/60-uke-battery-safety.conf
%dir %{_docdir}/uke-charge-control
%doc %{_docdir}/uke-charge-control/*
%dir %{_licensedir}/uke-charge-control
%license %{_licensedir}/uke-charge-control/LICENSE
%doc CHARGE-CONSOLIDATION.md
/usr/lib/udev/rules.d/89-uke-native-proximity.rules
%{_docdir}/uke-control/NATIVE-PROXIMITY-SELECTION.md
/usr/bin/uke-nfc-tag
/usr/lib/udev/rules.d/70-uke-nfc-ir.rules
%{_docdir}/uke-control/NFC-IR.md
%{_docdir}/uke-control/nfc-uapi-source.json
%{_docdir}/uke-control/NFC-CONSOLIDATION.md
%{_docdir}/uke-control/NFC-SOURCE.json
%license NFC-MIT-LICENSE NFC-GPL-2.0-only.txt NFC-Linux-syscall-note
/usr/bin/uke-speaker-runtime
/usr/bin/uke-speaker-gain-preflight
/usr/libexec/uke-speaker-prepare-data
/usr/lib/udev/rules.d/99-uke-speaker-discovery.rules
/usr/lib/systemd/system/uke-speaker-discovery@.service
/usr/libexec/uke-control/uke-speaker-discovery
/usr/lib/systemd/system/uke-speaker-provision@.service
/usr/lib/udev/rules.d/70-uke-speaker-provision.rules
%{_docdir}/uke-control/SPEAKER-RUNTIME-CONSOLIDATION.md
%license SPEAKER-RUNTIME-GPL-2.0 SPEAKER-RUNTIME-ORIGINAL-LICENSE
/usr/libexec/uke-control/brightness-curve
%config(noreplace) /etc/xdg/plasma-workspace/env/30-uke-brightness-curve.sh
%{_docdir}/uke-control/BRIGHTNESS-CURVE.md
%{_docdir}/uke-control/CRITICAL-ROLLBACK.md
%{_docdir}/uke-control/BOOT-HEALTH-OBSERVATION.md
/usr/libexec/uke-speaker-orientation
%config(noreplace) /etc/xdg/autostart/uke-speaker-orientation.desktop
%{_docdir}/uke-control/SPEAKER-ORIENTATION.md
%{_libexecdir}/uke-control/frontend-request
%{_libexecdir}/uke-control/update-status
%{_libexecdir}/uke-control/set-slot
%{_datadir}/polkit-1/actions/org.senemos.uke.update-status.policy
%license work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/LICENSE work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/shared/recovery/LICENSE-APACHE-2.0
%doc work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/README.md work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/CHANGELOG.md work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/CHARGING.md work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/DISPLAY.md work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/CHANNELS.md work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/SENSORS.md work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/DESKTOP.md work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/HARDWARE.md work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/DIAGNOSTIC.md work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/RESIZE.md work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/LIGHTS.md work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/CLI.md work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/BOOT-LAYOUT.md work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/OVERVIEW.md work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/REVIEW-2026-10-30.md work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/TUI.md work/uke-control/uke-control-2.8.1/work/uke-control/uke-control-2.8.1/MICROPHONE.md
/usr/share/wireplumber/scripts/uke-microphone.lua
%{_libdir}/wireplumber-0.5/libwireplumber-module-uke-microphone-policy.so
/usr/share/wireplumber/wireplumber.conf.d/96-uke-microphone-policy.conf
%{_unitdir}/plymouth-quit.service.d/50-uke-display-handoff.conf
%{_unitdir}/plymouth-quit-wait.service.d/50-uke-display-handoff.conf
/usr/bin/uke-control
/usr/bin/ukectl
%{_unitdir}/uke-background.slice
%{_userunitdir}/uke-background.slice
%{_unitdir}/user@.service.d/60-uke-background-io.conf
/usr/bin/uke-control-tui
/usr/share/bash-completion/completions/uke-control
/usr/libexec/uke-control/rgb-led
/usr/libexec/uke-control/torch-access
/usr/lib/udev/rules.d/91-uke-control-torch.rules
/usr/share/dbus-1/system.d/org.senemos.Uke.Torch.conf
/usr/share/dbus-1/system-services/org.senemos.Uke.Torch.service
/usr/share/polkit-1/actions/org.senemos.uke.torch.policy
/usr/share/selinux/packages/uke_control_rgb.pp
/usr/lib/systemd/system/uke-control-rgb.service
/usr/lib/sysusers.d/uke-control-rgb.conf
/usr/lib/udev/rules.d/91-uke-control-rgb.rules
/usr/share/dbus-1/system.d/org.senemos.Uke.Rgb.conf
/usr/share/dbus-1/system-services/org.senemos.Uke.Rgb.service
/usr/share/polkit-1/actions/org.senemos.uke.rgb.policy
%dir /usr/libexec/uke-control
/usr/libexec/uke-control/packages
/usr/libexec/uke-control/resize-system
/usr/libexec/uke-control/layout-manager
/usr/lib/udev/rules.d/91-uke-control-layout.rules
/usr/libexec/uke-control/vrr-min-load
/usr/libexec/uke-control/hardware-policy
/usr/lib/systemd/system/uke-control-cpu-sleep.service
/usr/lib/systemd/system/systemd-suspend.service.d/90-uke-cpu-sleep.conf
/usr/share/polkit-1/actions/org.senemos.uke.hardware-policy.policy
/usr/lib/modprobe.d/60-uke-control-vrr.conf
/usr/lib/systemd/system/uke-control.service
/usr/lib/systemd/system/uke-control-wake.service
/usr/lib/systemd/system/uke-control-cdc.service
/usr/lib/systemd/system/uke-control-flashlight.service
/usr/lib/udev/rules.d/90-uke-control-cdc.rules
%dir %{_unitdir}/serial-getty@ttyGS0.service.d
%{_unitdir}/serial-getty@ttyGS0.service.d/40-uke-serial-reset.conf
%dir /usr/lib/systemd/system/sleep.target.requires
/usr/lib/systemd/system/sleep.target.requires/uke-control-wake.service
/usr/lib/systemd/system-preset/80-uke-control.preset
/usr/lib/systemd/user/uke-control-moisture-notify.service
/usr/lib/systemd/user-preset/80-uke-control-user.preset
%dir %attr(0700,root,root) /var/lib/uke-control

/usr/libexec/uke-control/tests
/usr/libexec/uke-control/ssc-discovery
/usr/libexec/uke-control/ssc-sample
/usr/share/applications/uke-control-tests.desktop


%license LICENSE

%license BOOT-RUNTIME-LICENSE
%license BOOT-RUNTIME-LICENSE.GPL-3.0
%license BOOT-RUNTIME-THP-LICENSE
%doc BOOT-RUNTIME-README.md
%doc BOOT-RUNTIME-BLUETOOTH.md
%doc BOOT-RUNTIME-USB-TYPEC.md
%doc BOOT-RUNTIME-NATIVE-POWER-PROFILES.md
%doc BOOT-RUNTIME-TOUCH-RUNTIME.md
%doc BOOT-RUNTIME-SHUTDOWN-TRACE.md
/usr/libexec/senemos-uke/uke-native-power-profile-ready
/usr/libexec/senemos-uke/uke-touchscreen
/usr/libexec/senemos-uke/uke-touch-thp
/usr/lib/systemd/system/uke-touchscreen.service
/usr/lib/systemd/system-preset/80-uke-touchscreen.preset
/usr/lib/udev/rules.d/70-uke-touchscreen.rules
/usr/lib/modules-load.d/uke-touchscreen.conf
/usr/lib/modprobe.d/uke-touchscreen.conf
%dir /usr/lib/firmware/novatek
%dir /usr/lib/firmware/novatek/uke
/usr/lib/firmware/novatek/uke/nt36532-normal.bin
/usr/lib/systemd/system/uke-native-power-profile-ready.service
/usr/lib/udev/rules.d/72-uke-native-power-profile.rules
/usr/libexec/senemos-uke/uke-wifi-factory
/usr/lib/systemd/system/uke-wifi-factory.service
/usr/libexec/uke-bluetooth-address
/usr/lib/systemd/system/uke-bluetooth-address.service
/usr/lib/udev/rules.d/70-uke-bluetooth.rules
/usr/bin/uke-boot-status
/usr/bin/uke-usb-port
/usr/lib/systemd/system/uke-usb-observer.service
/usr/share/dbus-1/system.d/org.senemos.Uke.USB1.conf
/usr/lib/systemd/system/chronyd.service.d/70-uke-clock.conf
/usr/lib/modules-load.d/uke-system-heap.conf
/usr/lib/udev/rules.d/72-uke-system-heap.rules
/usr/lib/clock-epoch
%dir %{_unitdir}/plasmalogin.service.d
%{_unitdir}/plasmalogin.service.d/30-uke-native-drm.conf
%{_libexecdir}/senemos-uke/uke-shutdown-trace
%{_unitdir}/uke-shutdown-trace.service
%dir %{_unitdir}/power-profiles-daemon.service.d
%{_unitdir}/power-profiles-daemon.service.d/30-uke-state-home.conf
/usr/lib/systemd/system-preset/80-uke-boot.preset
/usr/share/senemos/boot/uke
/usr/lib/systemd/system/uke-cdc-acm.service
/usr/libexec/senemos-uke/uke-usb-network
# UKE_USB_RECOVERY31_FILES_BEGIN
%{_unitdir}/uke-usb-recovery.service
%{_unitdir}/multi-user.target.wants/uke-usb-recovery.service
%{_udevrulesdir}/92-uke-usb-recovery.rules
/usr/lib/NetworkManager/conf.d/92-uke-usb-recovery.conf
/usr/lib/NetworkManager/system-connections/uke-usb-recovery.nmconnection
/usr/lib/firewalld/zones/uke-recovery.xml
%{_unitdir}/uke-root-capacity.service.d/20-journal.conf
# UKE_USB_RECOVERY31_FILES_END
%config(noreplace) /etc/senemos/usb-sharing
/usr/lib/systemd/system-preset/80-uke-usb.preset
/usr/lib/systemd/system/uke-usb-network.service
/usr/lib/systemd/system/uke-usb-network-shell.service
/usr/lib/modprobe.d/uke-coresight-bringup.conf
/usr/lib/sysctl.d/60-uke-security.conf

%doc BOOT-RUNTIME-KERNEL-UPDATES.md
%doc BOOT-RUNTIME-USERDATA-AB.md
%doc BOOT-RUNTIME-RTC-PERSISTENCE.md
%doc BOOT-RUNTIME-MANAGED-FIRMWARE.md
/usr/bin/uke-kernel-update
%dir /etc/senemos
%config(noreplace) /etc/senemos/rollback.conf
%config(noreplace) /etc/senemos/kernel-update.conf
%config(noreplace) /etc/senemos/userdata-update.conf
/usr/lib/systemd/system/uke-userdata-accept.service
%{_unitdir}/uke-userdata-stage.service
/usr/lib/systemd/system/uke-userdata-fallback.service

/usr/lib/systemd/system/uke-rtc-counter-sync.service
/usr/lib/systemd/system/uke-rtc-counter-sync.timer
/usr/libexec/senemos-uke/uke-install-profile
/usr/lib/systemd/system/uke-clock-restore.service
/usr/lib/systemd/system/sysinit.target.wants/uke-clock-restore.service
/usr/lib/systemd/system/chronyd.service.d/75-uke-clock-floor.conf
/usr/lib/systemd/system/uke-install-profile.service
/usr/lib/systemd/system/uke-root-grow.service
/usr/lib/systemd/system/uke-rtc-sync.service
/usr/lib/systemd/system/uke-rtc-sync.timer

%license O82-COLOR-LICENSE
%doc O82-COLOR-PROFILE.md
%{_bindir}/uke-o82-color-profile

/usr/share/dnf5/libdnf.conf.d/60-uke-filelists.conf
%doc KERNEL-CONSOLIDATION.md

%changelog
* Sat Dec 05 2026 Uke Linux Maintainers - 3.51.0-1
- Archive directories as tar files under the background I/O budget.

* Sat Dec 05 2026 Uke Linux Maintainers - 3.50.0-1
- Run Mesa applications with a disposable cold shader cache.

* Fri Dec 04 2026 Uke Linux Maintainers - 3.49.0-1
- Add local face verification for the Plasma lock screen.

- Include bounded startup clock transitions in the boot event report.
* Fri Dec 04 2026 Uke Linux Maintainers - 3.48.0-1
- Add guarded use of the original Xiaomi MI FC2 charger verifier.

* Fri Dec 04 2026 Uke Linux Maintainers - 3.47.0-1
- Add independent metadata inventory and selected sensor observations.

* Fri Dec 04 2026 Uke Linux Maintainers - 3.46.0-1
- Add optional Iris H.264 encoding for BT.709 SDR conversions with original MKV audio.

* Fri Dec 04 2026 Uke Linux Maintainers - 3.45.0-1
- Add background file copying with verified limits on the source and destination disks.

* Fri Dec 04 2026 Uke Linux Maintainers - 3.44.0-1
- Add optional cyclic intra refresh to hardware Iris recording and local streaming.

* Fri Dec 04 2026 Uke Linux Maintainers - 3.43.0-1
- Add 8-bit hardware HEVC recording and local RTP and MPEG-TS output.

* Fri Dec 04 2026 Uke Linux Maintainers - 3.42.0-1
- Select the local AI context size and key/value cache precision.

* Fri Dec 04 2026 Uke Linux Maintainers - 3.41.0-1
- Select background I/O limits by file or directory on a physical disk.

* Fri Dec 04 2026 Uke Linux Maintainers - 3.40.0-1
- Allow local Vulkan inference to select partial or automatic GPU layer placement.

* Fri Dec 04 2026 Uke Linux Maintainers - 3.39.0-1
- Add opt-in retention previews and cleanup for automatic shader cache generations.

* Fri Dec 04 2026 Uke Linux Maintainers - 3.38.2-1
- Refresh the stale charge protection service after detached upgrades.

* Fri Dec 04 2026 Uke Linux Maintainers - 3.38.1-1
- Preserve install reasons for unchanged versions during userspace rollback.

* Fri Dec 04 2026 Uke Linux Maintainers - 3.38.0-1
- Gate opt-in DAMON cold advice with kernel free-memory watermarks.
- Hydrate exact signed Fedora userspace RPMs for offline rollback.

* Fri Dec 04 2026 Uke Linux Maintainers - 3.37.0-1
- Mirror Iris H.264 and optional Opus audio to a local MPEG transport stream.
- Add scoped foreground CPU pressure feedback and reversible USB host authorization.
- Isolate update status, manage background sharing, and tune bounded DAMON cold advice.

* Fri Dec 04 2026 Uke Linux Maintainers - 3.36.0-1
- Preserve shader-cache launch and management through the Control RPM.
- Carry the coordinated storage, display, boot health, Wi-Fi, zram and CEC changes.

* Fri Dec 04 2026 Uke Linux Maintainers - 3.35.0-1
- Keep the configured playback refresh rate during recent input.
- Hold a recording on its working default microphone during preferred device return.
- Compare UFS health and collector outcomes from saved reports.
- Read cached connectors on split MSM KMS devices.
- Check the persisted misc selector before a fallback reboot.

* Fri Dec 04 2026 Uke Linux Maintainers - 3.34.0-1
- Open and close authenticated ACM login and CDC-NCM maintenance networking.
- Allow independent settling time for preferred microphones.
- Recheck the clock, power supply and storage reserve before automatic boot staging writes.
- Configure a USB webcam through the existing owned gadget profile.
- Show cached UFS counter changes, runtime power transitions and report collection outcomes.
- Report HDMI-CEC receiver audio status and support time-limited loopback KRDP sessions.
- Defer automatic staging until the saved clock state can be verified.
- Inspect sensor metadata on demand and verify staged userspace rollback packages.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.33.0-1
- Consolidate the existing Waydroid and O82 factory interfaces.
- Query the TV display name over a configured HDMI-CEC adapter.
- Show a completed local report with collection timing and selected diagnostic fields.
- Audit signed userspace rollback inputs and report protected dependencies.
- Set up existing power supply device aliases before charging protection starts.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.32.0-1
- Stream private local model responses when requested.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.31.0-1
- Recheck compatible wired input at the normal night release before using the shorter refill allowance.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.30.0-1
- Keep future night schedules armed without redundant wakes during an active hold.
- Report available charge-pump fields during an explicit MI FC2 inspection.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.29.1-1
- Verify the documented native charge watcher alongside the legacy helper contract.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.29.0-1
- Set a separate I/O budget for each disk used by a background job.
- Select the guest working directory for Wine and DXVK applications.
- Query TV power over HDMI-CEC and chat with a private local model socket.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.28.0-1
- Export tone-mapped SDR WebM with Opus audio.
- Compare bounded, local diagnostic report summaries.
- Add a reversible KWin buffer age fallback profile.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.27.1-1
- Consider the active desktop clock alarm before an eligible overnight charge hold.
- Use the existing checked charging-band overlay for the legacy comparison.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.26.1-1
- Keep the exact legacy charging overlay order and verify the complete action catalog.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.26.0-1
- Add threshold-selected zram recompression and offline exact-version payload repair.
- Settle a preferred playback sink before returning to it.
- Add the stock tablet-mode-aware display rotation policy.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.25.0-1
- Learn overnight charging sessions and wake for eligible schedules.
- Respect external scanout and release timed charging on local unlock.
- Add optional read-only MI FC2 status for supported kernels.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.24.0-1
- Report per-device runtime power state and residency.
- Follow several mpv players and prioritize the focused fullscreen window.
- Limit optional background pressure adaptation to the selected foreground service.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.23.0-1
- Report UFS maintenance, WriteBooster and background operations.
- Identify validated board and panel variants in the local private report.
- Add HLG to the HDR-to-SDR converter and WoW64 DXVK prefix preparation.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.22.1-1
- Rearm overnight charging when a charger stays attached across nights.
- Recompute the next overnight start after a time zone change.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.22.0-1
- Add opt-in adaptive overnight charging and a local wake-time preference.
- Report schedule enrollment and service state independently.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.21.0-1
- Set custom bandwidth and operation limits for an individual I/O job.
- Share a portal-selected display or window through USB webcam output.
- Verify terminal menu coverage against the shipped action catalog.
- Verify files in an offline rollback root against the signed package bundle.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.20.0-1
- Control a television over a configured HDMI CEC adapter.
- Select optional microphone fallback order through the stock WirePlumber graph.
- Include the active KDE Wayland rendering backend in local diagnostics.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.19.1-1
- Continue verified unplug shutdown when display or input is unavailable.
- Check both existing display depth actions in the public CLI tests.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.19.0-1
- Read Focus Pen dock telemetry from the opt-in kernel provider.
- Prepare private Wine prefixes with verified 64-bit DXVK pairs.
- Convert tagged BT.2020 PQ video files to BT.709 SDR.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.18.0-1
- Follow an existing Fedora mpv session for adaptive fixed refresh.
- Add explicit USB CDC-NCM and ACM maintenance mode.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.17.2-1
- Preserve the rollback interpreter through Fedora build postprocessing.
- Keep PipeWire capture and playback format negotiation independent.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.17.1-1
- Qualify the new display action count in the full Rust suite.
- Stop audio monitoring when its PipeWire socket closes.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.17.0-1
- Expose the display mode planner as two read-only RGB depth actions.
- Report physical pen dimensions from evdev to standard USB HID hosts.
- Remove temporary RPM copies after verifying the staged rollback root.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.16.0-1
- Stage a signed userspace RPM rollback on a new offline Fedora root.
- Add a KWin software cursor profile independent of direct scanout.
- Lease runtime power management for the fitted USB Ethernet adapter.
- Monitor explicitly selected PipeWire audio nodes with bounded latency.
- Qualify the new night charging command and preserve legacy CLI parity.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.15.0-1
- Bound CPU PM QoS requests to the lifetime of one workload.
- Protect the desktop with a pressure-aware background scope.
- Serve offline CPU or Vulkan inference over a private Unix socket.
- Admit the fitted paired torch at the existing current limits.
- Feed an explicitly configured USB webcam gadget.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.14.0-1
- Bound application startup utilization hints to a temporary user service.
- Send Iris H.264 to a local RTP consumer while recording.
- Offer bounded DAMON cold advice for a private file mapping.
- Resolve Fedora Wine alternatives inside the FEX guest.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.13.0-1
- Select anonymous large page policy for an application.
- Offer a bounded one-shot zram recompression profile.
- Launch Wine Direct3D 11 with the Fedora FEX Vulkan profile.
- Record selected PipeWire audio with Iris video.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.12.0-1
- Record a selected camera with the Iris H.264 encoder.
- Apply background I/O limits to a selected physical disk.
- Allow an ordered playback fallback in stock WirePlumber.
- Expose guarded night charging through the supported OEM firmware interface.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.11.0-1
- Add a reversible KWin direct scanout fallback for the next compositor start.
- Add an opt-in guest Turnip profile for x86-64 Wayland applications in Fedora FEX.

* Thu Dec 03 2026 Uke Linux Maintainers - 3.10.0-1
- Use trained MST link data in the display planner.
- Preserve the offline charging power-key deadline.
- Report both USB pen barrel buttons.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.9.0-1
- Include cached USB and DisplayPort topology and independent kernel collectors in the local report.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.8.0-1
- Report device and WriteBooster wear ranges and UFS link events in the local CLI and reports.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.7.1-1
- Qualify the complete native CLI in the firmware ownership transition.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.7.0-1
- Use the supported OEM threshold-only operation for manual charge pairs.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.6.0-1
- Add a Focus Pen battery command, USB digitizer mode and display budget planner.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.5.2-1
- Include all declared Rust DRM and Adreno modules in the startup source archive.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.5.1-1
- Present a complete first offline charging frame and report Plymouth handoff timing.

* Wed Dec 02 2026 Uke contributors - 3.5.0-1
- Transfer the device-local firmware helper and transaction trigger to uke-firmware.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.4.0-1
- Report bounded kernel boot-event counts on demand.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.14-1
- Keep boot health monitoring active while kernel staging waits for sufficient power.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.13-1
- Verify a matching pending kernel trial without rewriting the inactive slot.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.12-1
- Initialize the qualified USB-C detector before checking input protection.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.11-1
- Subscribe to WirePlumber preferences and node lifecycle in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.10-1
- Discover the fitted WirePlumber graph and its input ports in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.9-1
- Keep fitted channel verification and recording-aware loopback lifetime in Rust.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.8-1
- Move Uke microphone routing decisions into a native WirePlumber module.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.7-1
- Link spawn working-directory handling to the stable glibc alias.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.6-1
- Derive conditional Adreno plugin dependencies with the current Fedora RPM tools.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.5-1
- Preserve earlier package ownership choices in Rust and refresh scoped NFC and sensor rules.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.4-1
- Preserve Speaker and Motion service state with the native RPM helper.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.3-1
- Use Rust for Pogo service preferences and power supply coldplug during upgrades.

* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.2-1
- Restore SSC, display, battery, and charge service preferences in Rust.

* Tue Dec 01 2026 Uke Linux Maintainers - 3.3.1-1
- Admit matched HyperOS 4 CDSP and local authentication firmware while retaining the existing cohort.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.2.2-1
- Apply both battery thresholds through the guarded pair operation.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.1.6-1
- Correct the combined native helper package verification commands.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.1.5-1
- Run the USB gadget and recovery policy through the native Rust helper.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.1.4-1
- Use native Rust logical swap, SELinux transaction helpers and shutdown tracing.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.1.3-1
- Use the Rust NT36532 touch fallback under the existing service and command.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.1.2-1
- Release configuration file locks after each repair and run Adreno sampling in Rust.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.1.1-1
- Preserve Iris recording orientation and use the native Rust O82 color command.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.1.0-1
- Add hardware rotation and mirroring to Iris recordings.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.21-1
- Build the guarded kernel updater with Rust under the existing command and service paths.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.20-1
- Run the speaker preflight, generic data cache and FastRPC service adapters in Rust.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.19-1
- Run speaker discovery and Pogo authentication through their native Rust helpers.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.18-1
- Use the Rust helper for verified device-local CDSP firmware and additive per-kernel preparation.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.17-1
- Use Rust for protected speaker provisioning, status and the existing gain ceiling.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.16-1
- Use the Rust charge controller for verified charging settings, firmware metadata and protection observations.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.15-1
- Use the Rust observer for battery snapshots, model output and the on-demand Battery1 service.
- Use Rust for the offline charging screen, sampled status and guarded power actions.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.14-1
- Maintain installation profiles, filesystem reconciliation and guarded clock services with the Rust helper.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.13-1
- Use Rust to follow the internal speaker routing from committed Wayland output rotation.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.12-1
- Use Rust to select, apply and restore dual external display layouts on Plasma and GNOME.
- Use Rust to select the touchscreen client for the running kernel.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.11-1
- Use Rust for the pogo keyboard backlight monitor and preserve PowerDevil hotplug refresh.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.10-1
- Use Rust for the Motion1 service, IIO frame handling and recovery.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.9-1
- Use Rust for CPU suspend, DSC, the MSM module loader and PowerDevil DDC settings.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.8-1
- Recover incomplete internal audio profiles through the Rust session helper.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.7-1
- Use Rust for Bluetooth and WLAN factory address admission and provisioning.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.6-1
- Use Rust for the native power-profile daemon readiness handoff.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.5-1
- Use Rust for the atomic FastRPC sensor cache and preserve existing generations.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.4-1
- Use Rust for the USB inventory observer and the read-only FM19511 tag client.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.3-1
- Use Rust for boot notifications and read-only boot prerequisite inspection.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.2-1
- Use Rust for the trusted offline charger target generator.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.2-1
- Publish the fitted sound card after the speaker provisioning job completes.
- Keep KScreen subprocesses in a UTF-8 locale.

* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.1-1
- Restore known UTC before calendar timers and order OOMD after swap.

* Mon Nov 30 2026 Uke Linux - 3.0.0-1
- Provide the Rust CLI and terminal interface in one Uke Control RPM.
- Consolidate the layout, shutdown and diagnostics commands into the Rust runtime.
- Retain content refresh and Iris screen recording through the existing desktop interfaces.
- Retire the C++ client SDK after migrating graphical consumers to the frontend command protocol.

* Sun Nov 29 2026 Uke Linux - 2.23.3-1
- Match the reviewed native repository fixture and keep the desktop media helpers.

* Sun Nov 29 2026 Uke Linux - 2.23.2-1
- Retain the complete repository schema in the inherited test fixture.

* Sun Nov 29 2026 Uke Linux - 2.23.1-1
- Match the H.264 level to the admitted 1080p30 output.

* Sun Nov 29 2026 Uke Linux - 2.23.0-1
- Add playback and idle refresh policy and a portal Iris recorder.

* Sun Nov 29 2026 Uke Linux - 2.22.0-1
- Build the terminal interface into the Uke Control executable.
- Keep ukectl and the legacy terminal command as aliases in the same runtime RPM.
- Use the Rust helper for guarded offline F2FS maintenance.
- Implement the confined RGB and flashlight services in Rust.
- Retire their internal C++ backend library from the runtime RPM.
- Preserve existing display settings when importing or restoring a brightness curve in Rust.
- Observe kernel and slot identity in Rust and keep slot selection with the guarded kernel updater.

* Sun Nov 29 2026 Uke Linux - 2.21.1-1
- Keep reviewed graphical terminal requests on the native Rust action client.
- Admit verified idle firmware preparation on the signed Fedora restore kernel.

* Sun Nov 29 2026 Uke Linux - 2.21.0-1
- Run the Uke Control command and terminal interface in Rust.
- Validate the shared background I/O slice in an unprivileged build environment.

* Sun Nov 29 2026 Uke Linux - 2.20.0-1
- Add the background storage I/O budget command.

* Sun Nov 29 2026 Uke Linux - 2.19.0-1
- Route Uke Control operational commands through ukectl.

* Sun Nov 29 2026 Uke Linux - 2.18.0-1
- Install the Rust ukectl command and startup helper.

* Sun Nov 29 2026 Uke Maintainers <75160848+MCC45TR@users.noreply.github.com> - 2.17.5-1
- Recover the fitted internal HiFi profile after an incomplete initial scan.
- Wait for both charge provider power supplies before admitting protection.
- Correct the Fedora hostname context and Bluetooth config directory mode.

* Sat Nov 28 2026 Uke Linux Maintainers - 2.17.3
- Supply the matched systemd generator for powered-off charging.

* Sat Nov 28 2026 Uke Linux Maintainers - 2.17.2
- Validate Fedora fuser results before removing owned ACM functions.

* Sat Nov 28 2026 Uke Linux Maintainers - 2.17.1
- Close the owned USB serial login prompt before releasing the ACM function.

* Sat Nov 28 2026 Uke contributors - 2.17.0-71
- Add optional sleep CPU hotplug and an admitted next-boot DSC sharing preference.

* Sat Nov 28 2026 Uke maintainers - 2.17.0-70
- Skip terminal reset sequences before ttyGS0 login.

* Sat Nov 28 2026 Uke Linux Maintainers - 2.17.0-68
- Preserve the fitted internal display content during resolution increases in Plasma.

* Sat Nov 28 2026 Uke Linux Maintainers - 2.17.0-67
- Verify the fitted provider before starting the protection observer.
- Bound automatic startup retries while the sysfs provider becomes ready.

* Sat Nov 28 2026 Uke Linux Maintainers - 2.17.0-66
- Start charge protection when its fitted auxiliary provider is ready.
- Tie service shutdown to provider removal or unbind.

* Fri Nov 27 2026 Uke Linux Maintainers - 2.17.0-65
- Wait for a valid KDE Wayland endpoint before reading display configuration.
- Keep the native boot notices and dock policy with the approved running-slot and firmware contracts.

* Fri Nov 27 2026 Uke Linux Maintainers - 2.17.0-62.10
- Show first-boot health notifications and retry the Plasma duplicate limit.
- Bind manual approval and on-demand fallback to the running trial and authenticated local user.
- Give the active desktop a bounded response window on ordinary enforced failures.

* Thu Nov 26 2026 Uke Linux Maintainers - 2.17.0-62.5
- Prepare native Iris firmware before activating an inactive kernel.

* Wed Nov 25 2026 Uke Linux Maintainers - 2.17.0-62.4
- Keep an older default boot bundle from replacing a healthy newer kernel.

* Mon Nov 23 2026 Uke Linux Maintainers - 2.17.0-62.1
- Grant the active local session access to MSM MST monitor DDC adapters.

* Fri Nov 20 2026 Uke Linux Maintainers - 2.17.0-62
- Hand the native panel from Plymouth to the Plasma greeter with bounded recovery.

* Fri Nov 20 2026 Uke Linux Maintainers - 2.17.0-61
- Skip replacing a trusted partition inventory when its contents match.

* Fri Nov 20 2026 Uke Linux Maintainers - 2.17.0-60
- Admit source-versioned normal kernels and bind the ABI to the signed RPM owner.

* Fri Nov 20 2026 Uke Linux Maintainers - 2.17.0-59
- Admit the exact normal 7.4.11 ABI and its merged kernel package ownership.

* Fri Nov 20 2026 Uke Linux Maintainers - 2.17.0-58
- Use the fitted USB property readers when the paired inspection attribute is absent.
- Skip the module parameter probe for default VRR settings.

* Fri Nov 20 2026 Uke Linux Maintainers - 2.17.0-57
- Recognize the reviewed normal 7.4.10 kernel in boot status, update staging and color profiles.

* Fri Nov 20 2026 Uke Linux Maintainers - 2.17.0-56
- Update the native boot identity fixture for the verified normal releases.

* Fri Nov 20 2026 Uke Linux Maintainers - 2.17.0-55
- Admit the next two normal kernel ABIs through the existing merged ownership checks.
- Read the swap signature and label together and retain all topology checks.

* Fri Nov 20 2026 Uke Linux Maintainers - 2.17.0-53
- Decode logical swap metadata once and recheck the exact live metadata before and after mapper validation.

* Fri Nov 20 2026 Uke Linux Maintainers - 2.17.0-52
- Admit the next normal kernel ABI with existing merged RPM and recovery checks.
- Consolidate JSON geometry queries during logical swap validation.

* Thu Nov 19 2026 Uke Linux Maintainers - 2.17.0-49
- Scan block uevent records in Bash during logical swap admission.

* Thu Nov 19 2026 Uke Linux Maintainers - 2.17.0-48
- Start charge protection once both systemd power-supply devices are available.

* Thu Nov 19 2026 Uke Linux Maintainers - 2.17.0-47
- Start the existing charge protection service after both power supplies exist.
- Retain the auxiliary bind path for earlier kernels and the provider checks.

* Thu Nov 19 2026 Uke Linux Maintainers - 2.17.0-46
- Validate complete signed ownership layouts for the unstable kernel payload.
- Preserve the split-package path for both existing slots and other variants.

* Thu Nov 19 2026 Uke Linux Maintainers - 2.17.0-45
- Ship the verified CDSP and pogo firmware importer with its Control consumer.

* Thu Nov 19 2026 Uke contributors - 2.17.0-44
- Validate existing boot and RPM Image bytes in place to reduce transient allocations.

* Thu Nov 19 2026 Uke contributors - 2.17.0-43
- Install the terminal client in the runtime that already requires it.
- Run one full swap admission when the initramfs has prepared its logical device.

* Thu Nov 19 2026 Uke contributors - 2.17.0-42
- Report the full-to-design capacity ratio from coherent battery readings.

* Thu Nov 19 2026 Uke contributors - 2.17.0-41
- Let queued USB recovery reloads finish after an explicit opt-out.

* Wed Nov 18 2026 Uke contributors - 2.17.0-40
- Support an explicit DNF opt-out from USB Ethernet recovery.

* Wed Nov 18 2026 Uke contributors - 2.17.0-39
- Keep the exact-version dependencies aligned with the Control package release.
- Offer four firmware-managed charge bands and the ukectl command alias.

* Wed Nov 18 2026 Uke contributors - 2.17.0-36
- Run USB shutdown tracing on request only.

* Wed Nov 18 2026 Uke contributors - 2.17.0-35
- Activate the fixed USB recovery profile without waiting for its own carrier.

* Wed Nov 18 2026 Uke contributors - 2.17.0-34
- Reconcile the old NetworkManager decision for the bound recovery interface.

* Wed Nov 18 2026 Uke contributors - 2.17.0-33
- Manage only the enabled USB recovery Ethernet device.
- Send root capacity diagnostics to the journal during boot.

# UKE_USB_RECOVERY31_HISTORY_BEGIN
* Wed Nov 18 2026 Uke contributors - 2.17.0-32
- Activate the optional USB Ethernet link in the installation transaction.

# UKE_USB_RECOVERY31_HISTORY_END
# UKE_PIDFD30_HISTORY_BEGIN
* Wed Nov 18 2026 Uke contributors - 2.17.0-30
- Wait for child exit notifications in the bounded command runner.

# UKE_PIDFD30_HISTORY_END
# UKE_UKECTL29_HISTORY_BEGIN
* Wed Nov 18 2026 Uke contributors - 2.17.0-29
- Use a backend-only startup helper, exact mapper reuse and notification-driven LED waits.

# UKE_UKECTL29_HISTORY_END
# UKE_SWAP_READY28_HISTORY_BEGIN
* Tue Nov 17 2026 Uke contributors - 2.17.0-28
- Reuse current-boot full swap admission before user sessions; preserve changed-state fallback.

# UKE_SWAP_READY28_HISTORY_END
# UKE_FACTORY_INPUTS27_HISTORY_BEGIN
* Tue Nov 17 2026 Uke contributors - 2.17.0-27
- Prepare existing private panel and video inputs from exact admitted packaged OEM sources.

# UKE_FACTORY_INPUTS27_HISTORY_END
# UKE_BOOT_STARTUP26_HISTORY_BEGIN
* Mon Nov 16 2026 Uke contributors - 2.17.0-26
- Serialize boot swap and setup USB operations; prepare the clock floor before sandboxing.

# UKE_BOOT_STARTUP26_HISTORY_END
# UKE_SUPER_SWAP25_HISTORY_BEGIN
* Mon Nov 16 2026 Uke contributors - 2.17.0-25
- Admit the qualified logical swap before file fallback; use the installed systemctl for setup USB reboot.

# UKE_SUPER_SWAP25_HISTORY_END
# UKE_SUPER_BOOT24_HISTORY_BEGIN
* Mon Nov 16 2026 Uke contributors - 2.17.0-24
- Preserve capability-gated seed4 profiles and destination slot identity in the existing updater.

# UKE_SUPER_BOOT24_HISTORY_END
* Sat Nov 14 2026 Uke contributors - 2.17.0-19
- Add the demand-leased Motion1 interface within Control; keep production admission closed.
- Preserve original sensor policy, private ownership and package rollback behavior.
- Retain the complete Control16 source recipe and closed-cover health fix.

* Fri Nov 13 2026 Uke contributors - 2.17.0-16
- Recognize coherent native closed-cover display blanking during boot health.
- Preserve critical checks, continuous observation and rollback preferences.

* Thu Nov 12 2026 Uke contributors - 2.17.0-15
- Compose native kernel ABI definitions with the original Fedora SELinux policy.
- Preserve original policy sources, local module preferences and enforcing state.

* Thu Nov 12 2026 Uke contributors - 2.17.0-14
- Fold pogo authentication and Plasma integration into existing Control.
- Admit the qualified 7.3.3 bridge family and block on request or stop events.
- Preserve trusted input checks, original desktops and service preferences.

* Thu Nov 12 2026 Uke contributors - 2.17.0-12
- Use original Fedora FastRPC through the existing Control session integration.
- Disable implicit journal socket mounts in the installed SELinux namespace.
- Preserve the accepted sensor registry when moving to private noswap RAM.
- Retire the private cache mount only when the incoming package removes its provider.
- Retain source/native regression gates and remove the legacy protocol runtime.

* Thu Nov 12 2026 Uke contributors - 2.17.0-6
- Preserve active Adaptive targets across SSC ownership and cache refresh.
- Respect enable and mask preferences; retain all qualified compiled sources.

* Thu Nov 12 2026 Uke contributors - 2.17.0-5
- Fold SSC service ownership into Control while preserving the current provider.
- Qualify the original Fedora library session path without selecting it yet.

* Thu Nov 12 2026 Uke contributors - 2.17.0-4
- Retain Adaptive17 project plugin and policy in the existing Control package.
- Preserve configuration and target preferences across ownership migration.
- Keep original KDE dependencies conditional on their consumers.

* Wed Nov 11 2026 Uke contributors - 2.17.0-3
- Consolidate unchanged battery observation and offline UI into Control.
- Preserve battery activation preferences and the current charge helper.

* Wed Nov 11 2026 Uke contributors - 2.17.0-2
- Replace short periodic wait ticks with one interruptible deadline.
- Preserve the protection interval,helper ownership and persistent settings.

* Wed Nov 11 2026 Uke contributors - 2.17.0-1
- Fold the existing charge helper,units and config ownership into Control.
- Add the explicit fixed online cap bridge and retain all prior features.
- Preserve user unit/profile state and the original zero-argument client ABI.

* Wed Nov 11 2026 Uke contributors - 2.16.0-2
- Select native proximity input only on kernels declaring its versioned ABI.
- Retain raw IIO, legacy-kernel discovery and every existing Control feature.

* Tue Nov 10 2026 Uke contributors - 2.16.0-1
- Fold the native NFC tag CLI and exact NFC/IR session rules into Control.
- Preserve existing paths, kernel ABI, distribution IR utility and matching TUI.

* Mon Nov 09 2026 Uke contributors - 2.15.0-2
- Key acceptance backups by all observed GPT metadata, not entries alone.
- Merge pending brightness curves across unrelated shutdown settings.
- Preserve rollback, runtime ownership and original desktop packages.

* Mon Nov 09 2026 Uke contributors - 2.14.0-1
- Fold guarded speaker provisioning into Control with the existing paths and sound-device trigger.
- Restore active services without retransmitting already staged calibration; retain gain223.

* Mon Nov 09 2026 Uke contributors - 2.13.0-1
- Queue a reversible OSS normal brightness curve for a fresh original Plasma session.
- Preserve other output preferences and refuse active or changed configurations.

* Mon Nov 09 2026 Uke contributors - 2.12.3-1
- Detect recovered ADSP crashes through native remoteproc crash history.
- Log unavailable health once without granting critical fallback authority.

* Sun Nov 08 2026 Uke contributors - 2.11.0-1
- Observe unapproved boots in every rollback mode and record the failed health check.
- Keep off-mode approval, slot selection and reboot disabled.

* Sun Nov 08 2026 Uke contributors - 2.10.0-1
- Fold the event-driven speaker session bridge into Control.
- Retain the existing executable/autostart paths, settings and kernel compatibility.

* Sat Nov 07 2026 Uke contributors - 2.9.0-3
- Keep composed shell scriptlets valid after empty retained RPM macro expansions.
- Check every complete expanded lifecycle body before the native build.

* Sat Nov 07 2026 Uke contributors - 2.9.0-2
- Require the matching terminal package and retain the existing SDK separately.
- Fold native private-color provisioning into Control and admit canonical future unstable versions.

* Sat Nov 07 2026 Uke contributors - 2.9.0-1
- Consolidate retained control and kernel delivery components in one runtime RPM.
- Load filelists for reliable original DNF file-dependency resolution.

* Thu Nov 05 2026 Uke contributors - 2.8.1-26
- Report automatic staging and rollback policy in terminal-width columns.
* Thu Nov 05 2026 Uke contributors - 2.8.1-25
- Report automatic staging and rollback policy in terminal-width columns.
* Wed Nov 04 2026 Uke contributors - 2.8.1-11
- Preserve newer installed versions and unavailable extras during channel changes.
- Honor kernel version locks and skip boot work for unchanged selections.
- Keep exact synchronization explicit and add signed offline solver tests.
- Handle scriptlet pipe errors without truncating successful receipts.
