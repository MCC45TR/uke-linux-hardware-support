Name:           uke-firmware-profiles
Version:        1.2.1
Release:        1%{?dist}
Summary:        Import verified local POCO Pad X1 firmware profiles
License:        MIT
URL:            https://github.com/MCC45TR/uke-linux-hardware-support
BuildArch:      noarch
ExclusiveArch:  aarch64
Source0:        firmware-profile.sh
Source1:        os4-firmware-profile.json
Source2:        uke-ssc-os4-profile.conf
Source3:        firmware-profiles.md
Source4:        LICENSE
Source5:        firmware-profile-test.sh
Source6:        uke-firmware-auto.service
BuildRequires:  bash
BuildRequires:  coreutils
BuildRequires:  diffutils
BuildRequires:  sed
BuildRequires:  findutils
BuildRequires:  jq
Requires:       bash
Requires:       coreutils >= 9.5
Requires:       diffutils
Requires:       e2fsprogs
Requires:       findutils
Requires:       gawk
Requires:       grep
Requires:       jq
Requires:       mtools
Requires:       policycoreutils
Requires:       sed
Requires:       systemd
Requires:       tar
Requires:       unzip
Requires:       util-linux-core
Requires:       uke-control(firmware-os4-cdsp-v1) >= 1
Requires:       uke-firmware >= 3.0.304.0-19

%description
Select the verified runtime firmware on POCO Pad X1 at boot from the
active stock firmware slot, with a packaged fallback and optional local
archive import. The package contains tools and integrity manifests.

%prep
%setup -q -c -T
install -Dm755 %{SOURCE0} src/firmware-profile.sh
install -Dm644 %{SOURCE1} manifests/os4-firmware-profile.json
install -Dm644 %{SOURCE4} LICENSE
install -Dm644 %{SOURCE3} firmware-profiles.md

%install
install -Dm755 src/firmware-profile.sh %{buildroot}%{_bindir}/uke-firmware-profile
install -Dm644 manifests/os4-firmware-profile.json %{buildroot}%{_datadir}/uke-firmware-profiles/os4-firmware-profile.json
install -Dm644 %{SOURCE2} %{buildroot}%{_prefix}/lib/systemd/system/uke-ssc-cache.service.d/60-uke-os4-profile.conf

install -Dm644 %{SOURCE6} %{buildroot}%{_prefix}/lib/systemd/system/uke-firmware-auto.service
for consumer in systemd-udevd.service systemd-udev-trigger.service systemd-modules-load.service; do
    dir=%{buildroot}%{_prefix}/lib/systemd/system/$consumer.wants
    install -d "$dir"
    ln -s ../uke-firmware-auto.service "$dir/uke-firmware-auto.service"
done

%check
bash %{SOURCE5} src/firmware-profile.sh manifests/os4-firmware-profile.json
test "$(%{buildroot}%{_bindir}/uke-firmware-profile --version)" = "%{version}"
cmp %{SOURCE0} %{buildroot}%{_bindir}/uke-firmware-profile
cmp %{SOURCE1} %{buildroot}%{_datadir}/uke-firmware-profiles/os4-firmware-profile.json

%preun
if [ "$1" -eq 0 ]; then
    %{_bindir}/uke-firmware-profile check-remove || exit $?
fi

%files
%license LICENSE
%doc firmware-profiles.md
%{_bindir}/uke-firmware-profile
%{_datadir}/uke-firmware-profiles/
%{_prefix}/lib/systemd/system/uke-firmware-auto.service
%{_prefix}/lib/systemd/system/systemd-udevd.service.wants/uke-firmware-auto.service
%{_prefix}/lib/systemd/system/systemd-udev-trigger.service.wants/uke-firmware-auto.service
%{_prefix}/lib/systemd/system/systemd-modules-load.service.wants/uke-firmware-auto.service
%dir %{_prefix}/lib/systemd/system/uke-ssc-cache.service.d
%{_prefix}/lib/systemd/system/uke-ssc-cache.service.d/60-uke-os4-profile.conf

%changelog
* Wed Dec 02 2026 Uke contributors - 1.2.1-1
- Keep the SSC binding during an active automatic selection and add a local packaged-profile override.

* Wed Dec 02 2026 Uke contributors - 1.2.0-1
- Select verified firmware from the active stock slot before device coldplug.

* Tue Dec 01 2026 Uke contributors - 1.1.2-1
- Allow the accepted fallback boot to remove an inactive failed profile.

* Tue Dec 01 2026 Uke contributors - 1.1.1-1
- Keep the sensor firmware binding installed while a runtime profile is selected.

* Tue Dec 01 2026 Uke contributors - 1.1.0-1
- Pair the CDSP profile with native managed-firmware admission.

* Tue Dec 01 2026 Uke contributors - 1.0.0-1
- Add verified local import and per-kernel selection for the HyperOS 4 runtime firmware.
