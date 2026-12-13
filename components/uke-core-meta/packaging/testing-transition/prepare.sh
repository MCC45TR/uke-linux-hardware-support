#!/usr/bin/env bash
# Reuse the exact signed Testing source and all of its existing payload and checks.
set -Eeuo pipefail
[[ $# == 2 && ! -e $2 ]]
echo "ef3d06f21c43db2a91263c983d24fdbbc57614f2dbb8978178602b2455d9cf10  $1" | sha256sum -c --strict
mkdir -m700 "$2"
here=$(realpath "$(dirname "$0")")
rpm2cpio "$1" | (cd "$2"; cpio -id --quiet)
cd "$2"
cp "$here"/{migrate.sh,uke-testing-transition.service,uke-testing-transition.timer} .
sed -i '
s/^Version: 1.0.7$/Version: 1.0.8/
s/^Release: 26%/Release: 1%/
s/^Source0:.*/Source0: uke-core-meta-1.0.7.tar.xz\nSource4: migrate.sh\nSource5: uke-testing-transition.service\nSource6: uke-testing-transition.timer\nRequires: curl gnupg2 rpm policycoreutils util-linux-core gawk systemd/
s/^%setup -q$/%setup -q -n uke-core-meta-1.0.7/
' uke-core-meta.spec
sed -i '
/^%install$/a install -Dm755 %{SOURCE4} %{buildroot}%{_libexecdir}/uke-testing-transition\ninstall -Dm644 %{SOURCE5} %{buildroot}%{_unitdir}/uke-testing-transition.service\ninstall -Dm644 %{SOURCE6} %{buildroot}%{_unitdir}/uke-testing-transition.timer
/^%check$/a bash -n %{SOURCE4}
/^%posttrans$/a systemctl daemon-reload >/dev/null 2>\&1 || :\nsystemctl enable --now uke-testing-transition.timer >/dev/null 2>\&1 || :
/^%preun$/a %systemd_preun uke-testing-transition.timer
/^%files$/a %{_libexecdir}/uke-testing-transition\n%{_unitdir}/uke-testing-transition.service\n%{_unitdir}/uke-testing-transition.timer
/^%changelog$/a * Sun Dec 13 2026 Uke Linux Maintainers - 1.0.8-1\n- Move managed Testing installations to signed Stable packages after the transaction.\n
' uke-core-meta.spec
rpmspec --parse --target aarch64 uke-core-meta.spec >/dev/null
