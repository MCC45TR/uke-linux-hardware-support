#!/usr/bin/env bash
# Exercise the rollback tool with two existing signed, dependency-free RPMs.
set -euo pipefail
export LC_ALL=C
[[ $# -ge 3 ]] || { echo "Usage: $0 OLDER_RPM NEWER_RPM TRUSTED_KEY [TRUSTED_KEY...]" >&2; exit 64; }
older=$(realpath -e -- "$1")
newer=$(realpath -e -- "$2")
shift 2
tool=$(realpath "$(dirname "$0")/../src/uke-userspace-rollback")
arch=$(uname -m)
fixture=$(mktemp -d)
trap 'rm -rf -- "$fixture"' EXIT
mkdir -p "$fixture"/{approved,current}/usr/lib/sysimage/rpm "$fixture"/{repos,packages}
for root in approved current; do
    for key; do rpmkeys --root "$fixture/$root" --import "$key"; done
done
prepare() {
    unshare -Ur -- dnf5 -C --no-plugins --setopt=reposdir="$fixture/repos" \
        --installroot="$fixture/$1" --releasever=rawhide --forcearch="$arch" \
        --setopt=localpkg_gpgcheck=1 --setopt=install_weak_deps=0 -y install "$2"
}
prepare approved "$older" > "$fixture/prepare-approved.log" 2>&1
prepare current "$newer" > "$fixture/prepare-current.log" 2>&1
name=$(rpm --root "$fixture/approved" -qp --qf '%{NAME}' "$older")
expected=$(rpm --root "$fixture/approved" -qp --qf '%{NEVRA}' "$older")
current=$(rpm --root "$fixture/current" -qp --qf '%{NEVRA}' "$newer")
[[ $expected != "$current" && $(rpm --root "$fixture/current" -q --qf '%{NAME}' "$name") == "$name" ]]
sha256sum "$fixture"/{approved,current}/usr/lib/sysimage/rpm/rpmdb.sqlite > "$fixture/rpmdb.before"
cp --reflink=auto "$older" "$fixture/packages/"
digest=$("$tool" capture "$fixture/approved" "$arch" "$fixture/packages" "$fixture/bundle" 8388608 "$name")
preview() { unshare -Ur -- "$tool" preview "$fixture/current" "$fixture/bundle" "$1"; }
preview "$digest" > "$fixture/preview.log" 2>&1
grep -Fq 'Downgrading:' "$fixture/preview.log"
grep -Fq 'Test mode enabled:' "$fixture/preview.log"
[[ $(rpm --root "$fixture/current" -q --qf '%{NEVRA}' "$name") == "$current" ]]
refuse() {
    if "$@" > "$fixture/refused.log" 2>&1; then
        printf 'Unexpected success for %s\n' "$*" >&2
        exit 1
    fi
}
printf 'keep this boot file\n' > "$fixture/boot-reference"
mkdir "$fixture/current/boot"
cp -- "$fixture/boot-reference" "$fixture/current/boot/sentinel"
stage() { unshare -Ur -- "$tool" stage "$fixture/current" "$fixture/bundle" "$1" "$2" "$3"; }
stage "$digest" "$fixture/staged" 134217728 > "$fixture/stage.log" 2>&1 || { cat "$fixture/stage.log"; exit 1; }
grep -Fq 'Downgrading:' "$fixture/stage.log"
[[ -f $fixture/staged/manifest.tsv && ! -e $fixture/staged/packages ]]
[[ $(rpm --root "$fixture/staged/root" -q --qf '%{NEVRA}' "$name") == "$expected" ]]
[[ $(rpm --root "$fixture/current" -q --qf '%{NEVRA}' "$name") == "$current" ]]
unshare -Ur -- rpm --root "$fixture/staged/root" -V "$name"
cmp "$fixture/boot-reference" "$fixture/staged/root/boot/sentinel"
verify() { unshare -Ur -- "$tool" verify "$1" "$fixture/bundle" "$digest"; }
stage_db=$fixture/staged/root/usr/lib/sysimage/rpm/rpmdb.sqlite
sha256sum "$stage_db" > "$fixture/staged-rpmdb.before"
verify "$fixture/staged/root"
refuse verify "$fixture/current"
grep -Fq 'offline RPM inventory differs' "$fixture/refused.log"
cp -a --reflink=auto -- "$fixture/staged/root" "$fixture/transferred"
verify "$fixture/transferred"
rpm --root "$fixture/approved" -qpl -- "$older" > "$fixture/older-files"
payload_file=
while IFS= read -r file; do
    if [[ $file == /usr/share/* && -f $fixture/transferred$file && ! -L $fixture/transferred$file ]]; then
        payload_file=$file
        break
    fi
done < "$fixture/older-files"
[[ -n $payload_file ]]
printf '%s\n' 'offline transfer damage fixture' >> "$fixture/transferred$payload_file"
refuse verify "$fixture/transferred"
grep -Fq 'Signed RPM payload verification failed' "$fixture/refused.log"
grep -Fq "$payload_file" "$fixture/refused.log"
sha256sum --check --strict "$fixture/staged-rpmdb.before"
cmp "$fixture/boot-reference" "$fixture/staged/root/boot/sentinel"
refuse stage "$digest" "$fixture/staged" 134217728
refuse stage "$digest" "$fixture/current/nested" 134217728
refuse stage "$digest" "$fixture/stage-budget" 1
[[ ! -e $fixture/stage-budget && ! -e $fixture/current/nested ]]
refuse "$tool" capture "$fixture/approved" "$arch" "$fixture/packages" "$fixture/over-limit" 1 "$name"
[[ ! -e $fixture/over-limit ]]
refuse preview "${digest//[0-9a-f]/0}"
payload=("$fixture/bundle/"*.rpm)
[[ ${#payload[@]} == 1 ]]
printf changed >> "${payload[0]}"
refuse preview "$digest"
refuse verify "$fixture/staged/root"
refuse stage "$digest" "$fixture/stage-corrupt" 134217728
[[ ! -e $fixture/stage-corrupt ]]
rm -- "$fixture/packages/"*.rpm
refuse "$tool" capture "$fixture/approved" "$arch" "$fixture/packages" "$fixture/missing" 8388608 "$name"
[[ ! -e $fixture/missing ]]
sha256sum --check --strict "$fixture/rpmdb.before"
printf 'Passed signed downgrade rehearsal, staged RPM installation, offline payload verification and invalid input refusals.\n'
