Name: uke-shader-cache
Version: 1.3.1
Release: 1%{?dist}
Summary: Per-application Mesa shader cache profiles
License: MIT
BuildArch: noarch
Source0: %{name}-%{version}.tar.gz
BuildRequires: bash
BuildRequires: coreutils
BuildRequires: grep
Requires: /usr/bin/mkdir
Requires: /usr/bin/cat
Requires: /usr/bin/ln
Requires: /usr/bin/mktemp
Requires: /usr/bin/rm
Requires: /usr/bin/rpm
Requires: /usr/bin/sha256sum
Requires: /usr/bin/sort

%description
Launch selected native and Flatpak applications with a persistent Mesa shader
cache and an application-level cache budget. Mesa handles cache eviction and
driver compatibility. The launcher also supports one-run cache bypass and Mesa
cache statistics. Select a cache generation to keep multiple driver versions'
cache data in separate directories.

%prep
%autosetup

%build

%install
install -Dm755 src/uke-shader-cache %{buildroot}%{_bindir}/uke-shader-cache

%check
bash tests/shader-cache.sh src/uke-shader-cache
test "$(bash src/uke-shader-cache --version)" = "%{name} %{version}"

%files
%license LICENSE
%doc docs/SHADER-CACHE.md
%{_bindir}/uke-shader-cache

%changelog
* Thu Dec 03 2026 Uke Linux project <75160848+MCC45TR@users.noreply.github.com> - 1.3.1-1
- Recognize the Uke tablet's Mesa package in automatic native cache generations.

* Thu Dec 03 2026 Uke Linux project <75160848+MCC45TR@users.noreply.github.com> - 1.3.0-1
- Keep separate cache generations by label or installed native Mesa RPM versions.

* Thu Dec 03 2026 Uke Linux project <75160848+MCC45TR@users.noreply.github.com> - 1.2.0-1
- Select installed Flatpak branches with separate Mesa caches per branch and architecture.

* Thu Dec 03 2026 Uke Linux project <75160848+MCC45TR@users.noreply.github.com> - 1.1.0-1
- Create optional desktop shortcuts for native and Flatpak shader cache profiles.

* Thu Dec 03 2026 Uke Linux project <75160848+MCC45TR@users.noreply.github.com> - 1.0.0-1
- Add opt-in native and Flatpak Mesa shader cache profiles.
