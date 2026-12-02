%global fedora_libcamera_release 3.fc46

Name: libcamera-uke
Version: 0.8.0
Release: 4%{?dist}
Summary: Uke camera SoftISP module for the Fedora libcamera ABI
License: LGPL-2.1-or-later AND MIT
URL: https://github.com/MCC45TR/uke-linux-hardware-support
ExclusiveArch: aarch64
Source0: https://gitlab.freedesktop.org/camera/libcamera/-/archive/v%{version}/libcamera-v%{version}.tar.bz2
Source1: 0001-ipa-register-ov13b10-analogue-gain.patch
Source2: uke-cam
Source3: generate-lsc-tuning.cpp
Patch0: 0001-optional-rpi-pisp.patch

BuildRequires: gcc-c++ meson ninja-build git-core binutils chrpath
BuildRequires: bash bzip2 coreutils findutils grep sed tar
BuildRequires: libatomic libyaml-devel libyuv-devel openssl-devel
BuildRequires: python3 python3-jinja2 python3-ply python3-pyyaml
BuildRequires: pkgconfig(systemd) systemd-devel
Requires: libcamera%{?_isa} = %{version}-%{fedora_libcamera_release}
Requires: libcamera-ipa%{?_isa} = %{version}-%{fedora_libcamera_release}
Requires: libcamera-tools%{?_isa} = %{version}-%{fedora_libcamera_release}

%description
A separately selected SoftISP module that adds the OV13B10 analogue gain
formula to the exact Fedora libcamera ABI. The uke-cam command selects the
module for its own process or for an explicitly selected application with
--app. Fedora loads the module through its IPA sandbox. The package includes
a helper for process-local OV08D10 lens shading.

%prep
printf '%%s  %%s\n' 58e8fd2c02a7094ea0e9628597f58268e0ff544f479c94e6ab39ddea5362b982 "%{SOURCE0}" | sha256sum -c --strict
printf '%%s  %%s\n' ec56d287e3d6667c909fd7008af5e4039db37d601c61a53e9d8e2a7850d2ddb6 "%{SOURCE1}" | sha256sum -c --strict
printf '%%s  %%s\n' a6b775f5920854895b6b680c0c496a857fd19fa614af3a80c1c49f65978aa2dd "%{SOURCE3}" | sha256sum -c --strict
%autosetup -p1 -n libcamera-v%{version}
git apply --whitespace=error "%{SOURCE1}"

%build
%meson --auto-features=auto -Dlibdw=disabled -Dlibunwind=disabled -Dpipelines=simple -Dipas=softisp -Dtest=false -Ddocumentation=disabled \
    -Dcam=disabled -Dqcam=disabled -Dlc-compliance=disabled -Dpycamera=disabled \
    -Dgstreamer=disabled -Dv4l2=disabled -Dtracing=disabled -Dsoftisp-gpu=disabled
ninja -C "%{_vpath_builddir}" -j%{_smp_build_ncpus} src/ipa/softisp/ipa_softisp.so
g++ -std=c++20 %{optflags} %{build_ldflags} -Wall -Wextra -Werror "%{SOURCE3}" -o generate-lsc-tuning

%install
module="%{buildroot}%{_libdir}/libcamera-uke/ipa/ipa_softisp.so"
install -Dm755 "%{_vpath_builddir}/src/ipa/softisp/ipa_softisp.so" "$module"
if readelf -d "$module" | grep -E '\((RPATH|RUNPATH)\)' > /dev/null; then
    chrpath -d "$module"
fi
install -d "%{buildroot}%{_bindir}"
sed 's|@LIBDIR@|%{_libdir}|' "%{SOURCE2}" > "%{buildroot}%{_bindir}/uke-cam"
chmod 0755 "%{buildroot}%{_bindir}/uke-cam"
install -Dm755 generate-lsc-tuning "%{buildroot}%{_libexecdir}/uke-camera/generate-lsc-tuning"

%check
set -o pipefail
module="%{buildroot}%{_libdir}/libcamera-uke/ipa/ipa_softisp.so"
readelf -h "$module" | grep -E 'Machine:[[:space:]]+AArch64'
readelf -d "$module" > module.dynamic
grep -F '[libcamera.so.0.8]' module.dynamic
if grep -E '\((RPATH|RUNPATH)\)' module.dynamic; then exit 1; fi
readelf --dyn-syms --wide "$module" > module.exports
grep -E '[[:space:]]ipaCreate$' module.exports
grep -E '[[:space:]]ipaModuleInfo$' module.exports
if find "%{buildroot}" -name '*.py' -o -name '*.pyc' | grep .; then exit 1; fi
test ! -e "$module.sign"
bash -n "%{buildroot}%{_bindir}/uke-cam"
env -u LIBCAMERA_IPA_MODULE_PATH "%{buildroot}%{_bindir}/uke-cam" --app /usr/bin/printenv LIBCAMERA_IPA_MODULE_PATH \
    | grep -Fx '%{_libdir}/libcamera-uke/ipa'
if "%{buildroot}%{_bindir}/uke-cam" --app cam; then exit 1; fi
generator="%{buildroot}%{_libexecdir}/uke-camera/generate-lsc-tuning"
readelf -h "$generator" | grep -E 'Machine:[[:space:]]+AArch64'
LC_ALL=C awk 'BEGIN {
    for (i = 0; i < 1870; i++) {
        byte = 0
        if (i == 96) byte = 1
        if (i >= 101 && i < 1869 && i %% 2) byte = 4
        if (i == 1869) byte = sum %% 255 + 1
        if (i > 96 && i < 1869) sum += byte
        printf "%%c", byte
    }
}' > test-eeprom.bin
test "$(stat -c '%%s' test-eeprom.bin)" = 1870
"$generator" < test-eeprom.bin > test-tuning.yaml
grep -Fx '        - ct: 5000' test-tuning.yaml
test "$(grep -Fo '1.000000' test-tuning.yaml | wc -l)" = 867
if "$generator" < /dev/null > rejected-tuning.yaml; then exit 1; fi
test ! -s rejected-tuning.yaml

%files
%license COPYING.rst LICENSES/LGPL-2.1-or-later.txt
%{_bindir}/uke-cam
%dir %{_libdir}/libcamera-uke
%dir %{_libdir}/libcamera-uke/ipa
%{_libdir}/libcamera-uke/ipa/ipa_softisp.so
%dir %{_libexecdir}/uke-camera
%{_libexecdir}/uke-camera/generate-lsc-tuning

%changelog
* Wed Dec 02 2026 Uke Linux Maintainers - 0.8.0-4
- Offer per-application access to the fitted OV13B10 analogue gain helper.

* Sat Nov 28 2026 Uke Linux Maintainers - 0.8.0-3
- Add a process-local lens shading tuning generator for the fitted OV08D10.

* Sat Nov 28 2026 Uke Linux Maintainers - 0.8.0-2
- Add an isolated test module for the fitted OV13B10.
