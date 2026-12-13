#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null
umask 077

if [[ $# != 2 ]]; then
    printf 'Usage: %s SIGNED_CONTROL_3.0.2_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
repo=$(git -C "$packaging" rev-parse --show-toplevel)
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]

parent_hash=75b41497889be5346f86944f7d187e4b0a65c81fb77d3ce6e5a9fd756176e2fc
spec_hash=6c6efdc12c53e64d9e05149f4b326045c6461f6ec8aff9251311b58bbd6424b1
rust_hash=04b4a3726232bddf365ce0e90fba99e18c85c8770fe90de9477fef713e6da4ce
next_rust_hash=e719f314e2d3c9a3ca5a1d0086f48a9445fe924f268b80ef0959d3b744148fd5
key_fingerprint=2204a661ea630a5303500085538797e72a3e4eca

work=$(mktemp -d)
publish=
trap 'rm -rf -- "$work"; if [[ -n $publish ]]; then rm -f -- "$publish"; fi' EXIT
mkdir "$work"/{rpmdb,SOURCES,SPECS,SRPMS,rust}
printf '%s  %s\n' "$parent_hash" "$parent" | sha256sum --check --strict --quiet
rpmkeys --dbpath "$work/rpmdb" --import "$repo/packaging/families/control-gui/copr-public-key.asc"
rpmkeys --dbpath "$work/rpmdb" --checksig -v "$parent" > "$work/signature"
[[ $(grep -Fc "$key_fingerprint: OK" "$work/signature") == 2 ]]
identity=$(rpm --dbpath "$work/rpmdb" -qp --qf '%{NAME}-%{VERSION}-%{RELEASE}.%{ARCH} %{SOURCEPACKAGE}' "$parent")
[[ $identity == 'uke-control-3.0.2-1.fc46.aarch64 1' ]]
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
mv -- "$work/SOURCES/uke-control.spec" "$work/parent.spec"
rust_source=$work/SOURCES/ukectl-rust-startup.tar.xz
printf '%s  %s\n' "$spec_hash" "$work/parent.spec" "$rust_hash" "$rust_source" |
    sha256sum --check --strict --quiet

(
cd "$work/rust"
tar --no-same-permissions -xJf "$rust_source"
git init -q --object-format=sha1
git config user.name 'Uke Linux Maintainers'
git config user.email 'uke-linux@users.noreply.github.com'
git add ukectl
# Recreate the exact Git archive already submitted for 3.1.0.
initial_date=2026-11-30T10:46:25+03:00
GIT_AUTHOR_DATE=$initial_date GIT_COMMITTER_DATE=$initial_date git commit -qm 'Import released Uke Control 3.0.2 Rust producer'
git apply "$packaging/iris-record-orientation.patch"
git add ukectl
release_date=2026-11-30T10:48:57+03:00
GIT_AUTHOR_DATE=$release_date GIT_COMMITTER_DATE=$release_date git commit -qm 'Use fitted Iris controls for recording orientation'
[[ $(git rev-parse HEAD) == c80c42b986eb1343545fce69ff50e0f3d9c196f5 ]]
git archive --format=tar HEAD ukectl | xz -6 -T1 > "$rust_source"
)
printf '%s  %s\n' "$next_rust_hash" "$rust_source" | sha256sum --check --strict --quiet

spec=$work/SPECS/uke-control.spec
sed -e 's/^%global uke_control_version 3\.0\.2$/%global uke_control_version 3.1.0/' \
    -e "s/^echo $rust_hash /echo $next_rust_hash /" \
    -e '/^%changelog$/a\* Mon Nov 30 2026 Uke Linux Maintainers - 3.1.0-1\n- Add hardware rotation and mirroring to Iris recordings.\n' \
    "$work/parent.spec" > "$spec"
rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
publish=$(mktemp --tmpdir="$(dirname -- "$output")" .uke-control-3.1.0.XXXXXXXX)
install -m644 "$work/SRPMS/uke-control-3.1.0-1.fc46.src.rpm" "$publish"
ln -T -- "$publish" "$output"
