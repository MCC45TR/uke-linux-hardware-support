#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C
umask 077

if [[ $# != 3 ]]; then
    printf 'Usage: %s SIGNED-INPUTS RPM-KEY-DB NEW-OUTPUT\n' "$0" >&2
    exit 2
fi
inputs=$(realpath -e "$1")
keydb=$(realpath -e "$2")
output=$(realpath -m "$3")
[[ ! -e $output && ! -L $output ]]
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
mkdir "$output" "$work/desktop-selection" "$work/desktop-selection/rpms"
bundle=$work/desktop-selection
parent=$inputs/uke-core-meta-1.1.2-1.fc46.src.rpm
desktop=$inputs/uke-desktop-metas-1.1.0-1.fc46.src.rpm
extras=$inputs/uke-desktop-extras-integration-1.0.0-1.fc46.src.rpm
rpmkeys --dbpath "$keydb" --checksig "$parent" "$desktop" "$extras"
rpm2cpio "$parent" | cpio -t --quiet |
    awk '{sub(/^\.\//, ""); if ($0 !~ /^[A-Za-z0-9_.+-]+$/ || $0 ~ /^\.+$/ || seen[$0]++) exit 1}'
rpm2cpio "$parent" | (cd "$output"; cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
rpm2cpio "$desktop" | cpio -i --quiet --to-stdout '*.spec' > "$work/desktop.spec"
install -m644 "$desktop" "$extras" "$bundle/"

for name in uke-desktop-metas uke-kde-plasma-meta uke-cutefish-meta uke-gnome-meta uke-plasma-controls uke-material-decoration; do
    case $name in
        uke-material-decoration) file=$inputs/$name-20261006.094154-8.fc46.aarch64.rpm; owner=uke-kde-plasma-meta ;;
        uke-gnome-meta|uke-plasma-controls) file=$inputs/$name-1.1.0-1.fc46.noarch.rpm; owner=$name ;;
        *) file=$inputs/$name-1.1.0-1.fc46.aarch64.rpm; owner=$name ;;
    esac
    rpmkeys --dbpath "$keydb" --checksig "$file"
    [[ $(rpm --dbpath "$keydb" -qp --qf '%{NAME}' "$file") == "$name" ]]
    install -m644 "$file" "$bundle/rpms/"
    rpm --dbpath "$keydb" -qp --qf '[%{FILEMODES:perms}\t%{FILEFLAGS:fflags}\t%{FILENAMES}\n]' "$file" |
        awk -F '\t' '
            $3 !~ /^\/usr\/[A-Za-z0-9_./+-]+$/ || $3 ~ /(^|\/)\.\.?($|\/)/ {exit 1}
            $1 ~ /^d/ {print "%dir " $3; next}
            $2 ~ /l/ {print "%license " $3; next}
            $2 ~ /d/ {print "%doc " $3; next}
            $2 != "" {exit 1}
            {print $3}
        ' >> "$bundle/$owner.files"
done

awk '
    /^Name: uke-desktop-metas$/ {copy=1; print "%package -n uke-desktop-metas"; next}
    /^%prep$/ {exit}
    copy {print}
' "$work/desktop.spec" | sed 's/^Version: 1\.1\.0$/Version: 1.2.0/' > "$work/desktop-packages"
sed -i '/^%package -n uke-kde-plasma-meta$/a License: MIT AND GPL-2.0-or-later AND LGPL-2.0-or-later\nRequires: kwin%{?_isa} >= 6.6\nProvides: uke-material-decoration = 20261006.094154-8.fc46\nProvides: uke-material-decoration%{?_isa} = 20261006.094154-8.fc46\nProvides: material-decoration = 20261006.094154-7.fc46\nProvides: material-decoration%{?_isa} = 20261006.094154-7.fc46\nObsoletes: uke-material-decoration <= 20261006.094154-8.fc46\nObsoletes: material-decoration < 20261006.094154-7.fc46\nConflicts: material-decoration' "$work/desktop-packages"
sed -i '/^%package -n uke-kde-plasma-meta$/,/^%description -n uke-kde-plasma-meta$/{ /^License: MIT$/d; }' "$work/desktop-packages"
sed -n '/^%posttrans -n uke-kde-plasma-meta$/,/^%files -n uke-desktop-metas$/{ /^%files /!p; }' "$work/desktop.spec" > "$work/desktop-files"
for file in "$bundle/"*.files; do
    sort -u "$file" -o "$file"
    package=${file##*/}
    printf '%%files -n %s -f %%{_builddir}/desktop-selection/%s\n\n' "${package%.files}" "$package"
done >> "$work/desktop-files"
tar --sort=name --mtime=@1796342400 --owner=0 --group=0 --numeric-owner \
    -cJf "$output/uke-desktop-selection.tar.xz" -C "$work" desktop-selection
archive_hash=$(sha256sum <"$output/uke-desktop-selection.tar.xz")
archive_hash=${archive_hash%% *}

spec=$output/uke-core-meta.spec
[[ $(grep -Ec '^Version:[[:space:]]+1\.1\.2$' "$spec") == 1 ]]
sed -i -E 's/^Version:([[:space:]]+)1\.1\.2$/Version:\11.2.0/' "$spec"
sed -i '/^Source3:/a Source4: uke-desktop-selection.tar.xz' "$spec"
sed -i "/^%prep\$/e cat '$work/desktop-packages'" "$spec"
sed -i "/^%changelog\$/e cat '$work/desktop-files'" "$spec"
sed -i '/^%prep$/a printf "%%s  %%s\\n" '"$archive_hash"' %{SOURCE4} | sha256sum --check --strict\ntar -xJf %{SOURCE4} -C %{_builddir}' "$spec"
sed -i '/^%check$/e cat /dev/stdin' "$spec" <<'INSTALL'
for input in %{_builddir}/desktop-selection/rpms/*.rpm; do
    rpm -qp --qf '[%{FILEMODES:perms}\t%{FILENAMES}\n]' "$input" |
    while IFS="$(printf '\t')" read -r mode path; do
        case "$mode" in d*) continue ;; esac
        test ! -e "%{buildroot}$path" && test ! -L "%{buildroot}$path" || exit 1
    done
    rpm2cpio "$input" | (cd %{buildroot}; cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
done

INSTALL
sed -i '/^%check$/r /dev/stdin' "$spec" <<'CHECK'
for input in %{_builddir}/desktop-selection/rpms/*.rpm; do
    rpm -qp --qf '[%{FILENAMES}|%{FILEDIGESTS}|%{FILELINKTOS}\n]' "$input" |
    while IFS='|' read -r path digest link; do
        if test -n "$link"; then
            test "$(readlink "%{buildroot}$path")" = "$link" || exit 1
        elif test -f "%{buildroot}$path"; then
            printf '%%s  %%s\n' "$digest" "%{buildroot}$path" | sha256sum --check --strict --quiet || exit 1
        else
            test -d "%{buildroot}$path" || exit 1
        fi
    done
done
xmllint --nonet --noout %{buildroot}/usr/lib/firewalld/policies/uke-kdeconnect.xml
CHECK
sed -i '/^%changelog$/a * Fri Dec 04 2026 Uke Maintainers - 1.2.0-1\n- Publish optional desktop selections with Core Meta and carry the Material decoration in the KDE selection.\n' "$spec"
rpmspec --target aarch64 --define 'dist .fc46' -q --qf '%{NAME} %{VERSION}-%{RELEASE}.%{ARCH}\n' "$spec"
