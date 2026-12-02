#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Build the next desktop selection from the exact published source recipe.
set -Eeuo pipefail
export LC_ALL=C
here=$(cd -- "$(dirname -- "$0")"; pwd)
out=$(realpath -m "${1:-$here/build/srpm}")
parent_url=https://download.copr.fedorainfracloud.org/results/mcc45tr/uke-linux-unstable/fedora-rawhide-aarch64/11405264-uke-desktop-metas/uke-desktop-metas-1.0.1-1.fc46.src.rpm
parent_digest=641029ba9082e90f389647830525d0be0507d91df330164d6c7a0cb4ce8dcbf0
epoch=1796169600
keyfile="$here/../control-gui/copr-public-key.asc"
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
mkdir -m700 "$stage/gpg" "$stage/keydb"
input=${UKE_DESKTOP_META_PARENT:-$stage/parent.src.rpm}
if [[ -z ${UKE_DESKTOP_META_PARENT:-} ]]; then
    curl --fail --location --silent --show-error --proto '=https' --proto-redir '=https' \
        --max-time 90 --max-filesize 2097152 "$parent_url" -o "$input"
fi
printf '%s  %s\n' "$parent_digest" "$input" | sha256sum -c -
fingerprint=$(gpg --homedir "$stage/gpg" --batch --show-keys --with-colons "$keyfile" 2>/dev/null |
    awk -F: '$1=="fpr" {print $10}')
[[ $fingerprint == 2204A661EA630A5303500085538797E72A3E4ECA ]]
rpmkeys --dbpath "$stage/keydb" --import "$keyfile"
rpmkeys --dbpath "$stage/keydb" --checksig "$input"
[[ $(rpm --dbpath "$stage/keydb" -qp --qf '%{NAME} %{EVR}' "$input") == 'uke-desktop-metas 1.0.1-1.fc46' ]]

top="$out/rpmbuild"
mkdir -p "$top"/{BUILD,BUILDROOT,RPMS,SRPMS,SOURCES,SPECS}
rpm2cpio "$input" > "$stage/parent.cpio"
mkdir "$stage/parent"
(cd "$stage/parent"; cpio -idm --quiet --no-absolute-filenames < "$stage/parent.cpio")
for file in uke-control-2.8.1.tar.xz uke-control-frontend-contract.tar.xz uke-control-published-spec.txt input.json copr-public-key.asc; do
    install -m644 "$stage/parent/$file" "$top/SOURCES/$file"
done
install -m644 "$here/krdp-plasma-profile.sh" "$top/SOURCES/krdp-plasma-profile.sh"

awk '
    /^Version: 1[.]0[.]1$/ { $2="1.1.0"; versions++ }
    /^Source4:/ { print; print "Source5: krdp-plasma-profile.sh"; sources++; next }
    /^%package -n / { plasma=($3=="uke-kde-plasma-meta") }
    /^Requires: kscreen$/ && plasma { print "Recommends: krdp"; selection++ }
    /^%description -n uke-kde-plasma-meta$/ { description=1 }
    /^Hardware support is tested separately[.]$/ && description {
        print "Fedora KRDP adds Remote Desktop to System Settings in a running Plasma"
        print "Wayland session. Users enable sharing and configure access in KDE."
        print "The desktop selection leaves the RDP firewall and session settings alone."
        description=0
    }
    /^%build$/ {
        print "bash %{SOURCE5} %{_builddir}/uke-control-2.8.1/work/uke-meta-integration/uke-meta-integration-1.0.0/work/uke-desktop-metas/uke-desktop-metas-1.0.0/work/uke-desktop-metas/uke-desktop-metas-1.0.0"
        prep++
    }
    /^%changelog$/ {
        print
        print "* Wed Dec 02 2026 Uke contributors - 1.1.0-1"
        print "- Recommend Fedora KRDP in the Plasma Wayland desktop selection."
        print ""
        next
    }
    { print }
    END { if (versions!=5 || sources!=1 || selection!=1 || prep!=1) exit 1 }
' "$stage/parent/uke-desktop-metas.spec" > "$top/SPECS/uke-desktop-metas.spec"

rpmspec --target aarch64 --define 'dist .fc46' -q --qf '%{NAME} %{EVR}\n' "$top/SPECS/uke-desktop-metas.spec" |
    sort > "$stage/actual"
for name in uke-cutefish-meta uke-desktop-metas uke-gnome-meta uke-kde-plasma-meta uke-plasma-controls; do
    printf '%s 1.1.0-1.fc46\n' "$name"
done > "$stage/expected"
cmp "$stage/expected" "$stage/actual"
touch -d "@$epoch" "$top/SOURCES/"* "$top/SPECS/uke-desktop-metas.spec"
(
    cd "$top"
    SOURCE_DATE_EPOCH=$epoch rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' \
        --define '_buildhost uke-builder' --define 'use_source_date_epoch_as_buildtime 1' \
        --define '_topdir .' SPECS/uke-desktop-metas.spec
)
install -m644 "$top/SRPMS/uke-desktop-metas-1.1.0-1.fc46.src.rpm" "$out/"
