Name: uke-firmware-303060
Version: 3.0.306.0
Release: 1%{?dist}
Summary: Offline Uke firmware import profile for HyperOS 3.0.306.0
License: MIT
BuildArch: noarch
Source0: archives
Source1: images
BuildRequires: gawk
Requires: uke-control >= 3.82.0
%description
Version and regional image inventories for Uke Control. Use the original
OEM ZIP for offline staging. This package does not contain proprietary
images or modify device partitions.

%prep
%setup -q -T -c
%install
install -Dm644 %{SOURCE0} %{buildroot}%{_datadir}/uke-control/firmware/303060/archives
install -Dm644 %{SOURCE1} %{buildroot}%{_datadir}/uke-control/firmware/303060/images
%check
awk '
 NF!=4 || length($4)!=64 || $4!~/^[a-f0-9]+$/ || $3!~/^[0-9]+$/ || seen[$1,$2]++ {bad=1}
 {count[$1]++}
 END {for (id in count) if(count[id]!=22) bad=1; exit (NR==0 || bad)}
' %{SOURCE1}
cmp %{SOURCE0} %{buildroot}%{_datadir}/uke-control/firmware/303060/archives
cmp %{SOURCE1} %{buildroot}%{_datadir}/uke-control/firmware/303060/images
%files
%{_datadir}/uke-control/firmware/303060/
%changelog
* Tue Dec 15 2026 Uke Linux Maintainers - 3.0.306.0-1
- Add offline firmware import data for matching OEM archives.
