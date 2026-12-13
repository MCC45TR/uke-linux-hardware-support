#!/usr/bin/bash
# shellcheck disable=SC1091,SC2154,SC2329,SC2016
set -Eeuo pipefail
if ((EUID)); then exec unshare -Ur bash "$0"; fi
cd "$(dirname "$0")"
source ./migrate.sh
# SELinux relabeling of the real system is outside this isolated file test.
restorecon() { :; }
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
mkdir -p "$root"/{etc/{uke-control,pki/rpm-gpg,yum.repos.d,dnf/repos.override.d},work,var/lib/uke-control}
config=$root/etc/uke-control/channel
repo=$root/etc/yum.repos.d
override=$root/etc/dnf/repos.override.d
printf 'fixture\n' > "$root/work/pubkey.gpg"
printf 'test\n' > "$config"
printf '[personal]\nenabled=1\nbaseurl=https://example.org/\n' > "$root/original"
cp "$root/original" "$repo/mixed.repo"
printf '[uke-selected]\nbaseurl=%s-test/fedora-rawhide-$basearch/\nenabled=1\n' "$url" >> "$repo/mixed.repo"
printf '[%s]\nenabled=1\n' "$testing" > "$override/zz-uke-control.repo"
printf '[%s:custom:other]\nenabled=0\n' "$testing" > "$repo/custom.repo"
cp "$repo/custom.repo" "$root/custom"
printf 'unstable\n' > "$config"
migrate "$root" "$root/work"
grep -qx unstable "$config"
grep -q uke-selected "$repo/mixed.repo"
printf 'test\n' > "$config"
printf '[uke-linux-test]\nbaseurl=https://example.org/personal\n' > "$repo/collision.repo"
if bash -euc 'source migrate.sh; migrate "$1" "$1/work"' _ "$root"; then exit 1; fi
grep -qx test "$config"
[[ ! -e $repo/uke-testing-transition.repo ]]
unlink "$repo/collision.repo"
journal=$root/var/lib/uke-control/channel-operation
printf 'phase=rpm_started\nchannel=test\n' > "$journal"
if bash -euc 'source migrate.sh; migrate "$1" "$1/work"' _ "$root"; then exit 1; fi
printf 'phase=complete\nchannel=test\n' > "$journal"
# Simulate a stop after preparing the target repository.
( publish_file() { if [[ $2 == */mixed.repo ]]; then exit 23; fi; cp "$1" "$2"; }
  migrate "$root" "$root/work" ) && exit 1 || [[ $? == 23 ]]
grep -qx test "$config"
migrate "$root" "$root/work"
grep -qx stable "$config"
[[ ! -e $journal && -s $journal.testing ]]
cmp "$root/original" "$repo/mixed.repo"
cmp "$root/custom" "$repo/custom.repo"
[[ ! -e $override/zz-uke-control.repo ]]
grep -Fxq 'gpgcheck=1' "$repo/uke-testing-transition.repo"
grep -Fxq "[$stable]" "$repo/uke-testing-transition.repo"
migrate "$root" "$root/work"
printf 'Testing migration, interruption recovery and Dev isolation passed.\n'
