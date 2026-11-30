#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C
umask 077

if [[ $# != 2 ]]; then
    printf 'Usage: %s SIGNED_CONTROL_3.0.1_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
repo=$(git -C "$packaging" rev-parse --show-toplevel)
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]

parent_hash=572f41462bf3cd46367a5c686a8bd39f9f1656cca007caee8659864c60f1809e
spec_hash=ec0780933157564019dd4cbdac6ac1e48f0e4064f3436274593965e0bf751d15
rust_hash=c2a187b9de508d76c63a1742615b5a53cbbd07f11cb0fa1fec2a980bf9027199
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
[[ $identity == 'uke-control-3.0.1-1.fc46.aarch64 1' ]]
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
mv -- "$work/SOURCES/uke-control.spec" "$work/parent.spec"
rust_source=$work/SOURCES/ukectl-rust-startup.tar.xz
printf '%s  %s\n' "$spec_hash" "$work/parent.spec" "$rust_hash" "$rust_source" |
    sha256sum --check --strict --quiet

tar --no-same-permissions -xJf "$rust_source" -C "$work/rust"
sed -i 's/^version = "3\.0\.1"$/version = "3.0.2"/' "$work/rust/ukectl/Cargo.toml"
git -C "$work/rust" apply "$packaging/kscreen-utf8.patch"
archive_args=(--sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner)
tar "${archive_args[@]}" -cJf "$rust_source" -C "$work/rust" ukectl
read -r next_rust_hash _ < <(sha256sum "$rust_source")
tar "${archive_args[@]}" --mode=u=rwX,go=rX -cJf "$work/SOURCES/uke-control-speaker-discovery.tar.xz" \
    -C "$packaging/speaker-discovery" .

spec=$work/SPECS/uke-control.spec
sed -e 's/^%global uke_control_version 3\.0\.1$/%global uke_control_version 3.0.2/' \
    -e "s/^echo $rust_hash /echo $next_rust_hash /" \
    -e '/^%changelog$/a\* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.2-1\n- Publish the fitted sound card after the speaker provisioning job completes.\n- Keep the KScreen subprocess in a UTF-8 locale.\n' \
    "$work/parent.spec" > "$spec"
bash "$packaging/fold-speaker-discovery-spec.sh" "$spec"
rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
publish=$(mktemp --tmpdir="$(dirname -- "$output")" .uke-control-3.0.2.XXXXXXXX)
install -m644 "$work/SRPMS/uke-control-3.0.2-1.fc46.src.rpm" "$publish"
ln -T -- "$publish" "$output"
