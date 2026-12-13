#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C
umask 077

if [[ $# != 5 ]]; then
    printf 'Usage: %s CORE-SRPM VERSION RPM-KEY-DB INPUT-DIRECTORY NEW-OUTPUT\n' "$0" >&2
    exit 2
fi
assets=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
parent=$(realpath -e -- "$1")
version=$2
keydb=$(realpath -e -- "$3")
inputs=$(realpath -e -- "$4")
output=$(realpath -m -- "$5")
[[ $version =~ ^3\.[0-9]+\.0$ && ! -e $output && ! -L $output ]]
parent_hash=$(sha256sum < "$parent")
# The shared preparation record pins the unpublished 3.33.0 intake for TV
# names, reports, charging coldplug and offline rollback audit.
prepared_hash=0446f64a0d71bf28923739bfcaf796bd9f2c1439b833576583da7e9bddaffc6a
if [[ ${parent_hash%% *} != "$prepared_hash" ]]; then
    rpmkeys --dbpath "$keydb" --checksig "$parent"
fi
[[ $(rpm -qp --dbpath "$keydb" --qf '%{NAME}:%{SOURCEPACKAGE}' "$parent") == uke-control:1 ]]
old_version=$(rpm -qp --dbpath "$keydb" --qf '%{VERSION}' "$parent")
[[ $old_version =~ ^3\.[0-9]+\.[0-9]+$ ]]
if [[ ${parent_hash%% *} != "$prepared_hash" || $version != "$old_version" ]]; then
    (( $(cut -d. -f2 <<< "$version") > $(cut -d. -f2 <<< "$old_version") ))
fi

work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
mkdir "$work/sources" "$work/media-runtime" "$work/media-runtime/payload" "$work/media-runtime/retained-inputs"
stage=$work/media-runtime
rpm2cpio "$parent" | cpio -t --quiet |
    awk '{ sub(/^\.\//, ""); if ($0 !~ /^[A-Za-z0-9_.+-]+$/ || seen[$0]++) exit 1 }'
rpm2cpio "$parent" | (cd "$work/sources"; cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)

while read -r digest name; do
    printf '%s  %s\n' "$digest" "$inputs/$name" | sha256sum -c --strict --quiet
    rpmkeys --dbpath "$keydb" --checksig "$inputs/$name"
    install -m644 "$inputs/$name" "$stage/retained-inputs/"
    [[ $name == *.aarch64.rpm ]] || continue
    rpm2cpio "$inputs/$name" | cpio -t --quiet |
        awk '{ sub(/^\.\//, ""); if ($0 !~ /^(etc|usr|var)\/[A-Za-z0-9_./+-]+$/ || $0 ~ /(^|\/)\.\.?($|\/)/ || seen[$0]++) exit 1 }'
    rpm2cpio "$inputs/$name" | (cd "$stage/payload"; cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
done <<'INPUTS'
49523c0de3bbd04de51dac2702dcfce6e0fa01d0e3d08fe2e676876417a49986 uke-waydroid-integration-0.1.0-9.fc46.aarch64.rpm
632d7d2d333f37e02711bd7e777d162e1c8d7f71ab34683d70cddad0d19e336e uke-waydroid-integration-0.1.0-9.fc46.src.rpm
33052c8ec8f9bd57e018ebbf4f531d89f168363d1bb7d63ce780046cfa06cfde uke-o82-color-profile-0.8.1-1.fc46.src.rpm
INPUTS

# Recompile the exact factory utility from its source. The primary command
# continues to serve all existing Rust entry points and delegates the factory-only forms.
mkdir "$stage/color"
rpm2cpio "$inputs/uke-o82-color-profile-0.8.1-1.fc46.src.rpm" |
    (cd "$stage/color"; cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
mkdir -p "$stage/color/stock-profile"
mv "$stage/color/"{local.hpp,oem-video.hpp} "$stage/color/stock-profile/"
install -Dpm644 "$stage/color/LICENSE" "$stage/payload/usr/share/licenses/uke-o82-color-profile/LICENSE"
install -Dpm644 "$stage/color/O82-COLOR-PROFILE.md" "$stage/payload/usr/share/doc/uke-o82-color-profile/O82-COLOR-PROFILE.md"
install -Dpm755 "$assets/waydroid-policy-refresh.sh" "$stage/payload/usr/libexec/uke-control/waydroid-policy-refresh"
mkdir "$stage/waydroid-source"
rpm2cpio "$inputs/uke-waydroid-integration-0.1.0-9.fc46.src.rpm" |
    (cd "$stage/waydroid-source"; cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
tar -xJf "$stage/waydroid-source/uke-waydroid-integration-0.1.0.tar.xz" -C "$stage/waydroid-source"

# Restore readable modes hidden by the source worker's private umask.
find "$stage/payload" -type d -exec chmod a+rx {} +
find "$stage/payload" -type f -exec chmod a+r {} +
(cd "$stage/payload"; find etc usr var \( -type l -o -type f \) -printf '/%p\n' | sort) > "$stage/payload-paths"
awk '/^\/etc\// {print "%config(noreplace) " $0; next}
     /^\/usr\/share\/licenses\// {print "%license " $0; next}
     /^\/usr\/share\/doc\// {print "%doc " $0; next}
     {print}' "$stage/payload-paths" > "$stage/rpm-files"
printf '%s\n' '/usr/libexec/uke-control/o82-factory-profile' >> "$stage/rpm-files"
tar --sort=name --mtime=@1796256000 --owner=0 --group=0 --numeric-owner \
    -cJf "$work/sources/uke-media-runtime-fold.tar.xz" -C "$work" media-runtime
media_hash=$(sha256sum < "$work/sources/uke-media-runtime-fold.tar.xz")
media_hash=${media_hash%% *}

archive=$work/sources/ukectl-rust-startup.tar.xz
spec=$work/sources/uke-control.spec
old_hash=$(sha256sum < "$archive")
old_hash=${old_hash%% *}
tar -xJf "$archive" -C "$work"
for path in Cargo.toml tools/fastrpc-integration/Cargo.toml tools/speaker-runtime/Cargo.toml; do
    test "$(grep -Ec '^version = "3\.[0-9]+\.[0-9]+"$' "$work/ukectl/$path")" = 1
    sed -Ei "s/^version = \"3\.[0-9]+\.[0-9]+\"\$/version = \"$version\"/" "$work/ukectl/$path"
done
cli=$work/ukectl/src/bin/uke-o82-color-profile.rs
test "$(grep -Fc 'if let Err(error) = ukectl::o82_color::run(&args) {' "$cli")" = 1
sed -i '/^    if let Err(error) = ukectl::o82_color::run/i\    if matches!(args.first().and_then(|arg| arg.to_str()),\n        Some("--check-factory" | "--factory-icc-preview" | "--factory-gamut-preview"))\n    {\n        use std::os::unix::process::CommandExt;\n        let error = std::process::Command::new("/usr/libexec/uke-control/o82-factory-profile").args(&args).exec();\n        eprintln!("O82 factory profile: {error}");\n        return std::process::ExitCode::FAILURE;\n    }' "$cli"
tar --sort=name --mtime=@1796256000 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work" ukectl
new_hash=$(sha256sum < "$archive")
new_hash=${new_hash%% *}

test "$(grep -Fxc "%global uke_control_version $old_version" "$spec")" = 1
test "$(grep -Fc "$old_hash" "$spec")" = 1
! grep -Eq '^(Source400:|%global __requires_exclude_from)' "$spec"
sed -i -e "s/^%global uke_control_version $old_version\$/%global uke_control_version $version/" \
    -e "s/$old_hash/$new_hash/" \
    -e '/^Provides: uke-o82-color-profile\|^Obsoletes: uke-o82-color-profile/s/0\.7\.0-2/0.8.1-1/' \
    -e '/^Source144:/a Source400: uke-media-runtime-fold.tar.xz\n%global __requires_exclude_from ^/var/lib/waydroid/overlay/system/bin/uke-vulkan-check$\n%global __provides_exclude_from ^/var/lib/waydroid/overlay/system/bin/uke-vulkan-check$\nRequires: (waydroid-selinux if waydroid)\nRequires: (selinux-policy-targeted if waydroid)\nRequires: (uke-kernel-default(waydroid-netd) >= 1 if (waydroid and senemos-uke-linux-kernel-mainline-unstable-singleboot))\nRequires(posttrans): /usr/bin/rpm /usr/bin/systemd-tmpfiles\nProvides: uke-waydroid-integration = 0.1.0-9%{?dist}\nProvides: uke-waydroid-integration%{?_isa} = 0.1.0-9%{?dist}\nProvides: uke-waydroid-diagnostics = 0.1.0-9%{?dist}\nObsoletes: uke-waydroid-integration <= 0.1.0-9%{?dist}\nObsoletes: uke-waydroid-diagnostics < 0.1.0-4' \
    -e "/^%prep\$/a printf '%%s  %%s\\\\n' $media_hash %{SOURCE400} | sha256sum -c --strict --quiet\ntar -xJf %{SOURCE400} -C %{_builddir}" \
    -e '/^%build$/a (\ncd %{_builddir}/media-runtime/color\ng++ -std=c++20 %{optflags} -UNDEBUG -Wall -Wextra -Werror o82-color-profile.cpp $(pkg-config --cflags --libs json-c lcms2 openssl) %{build_ldflags} -o o82-factory-profile\n)' \
    -e '/^%install$/a (\nsource=%{_builddir}/media-runtime\nwhile IFS= read -r path; do test ! -e "%{buildroot}$path" && test ! -L "%{buildroot}$path" || exit 1; done < "$source/payload-paths"\nmkdir -p %{buildroot}\ncp -a "$source/payload/." %{buildroot}/\ninstall -Dpm755 "$source/color/o82-factory-profile" %{buildroot}%{_libexecdir}/uke-control/o82-factory-profile\n)' \
    -e '/^%check$/a source=%{_builddir}/media-runtime\n%{buildroot}%{_libexecdir}/uke-control/o82-factory-profile --self-test\n(cd "$source/waydroid-source/uke-waydroid-integration-0.1.0" && sh uke-waydroid/tests/prepare.sh)\nreadelf -l %{buildroot}/var/lib/waydroid/overlay/system/bin/uke-vulkan-check | grep -F /system/bin/linker64\nwhile IFS= read -r path; do\n  if test -L "$source/payload$path"; then\n    test "$(readlink "$source/payload$path")" = "$(readlink "%{buildroot}$path")" || exit 1\n  else\n    cmp "$source/payload$path" "%{buildroot}$path" || exit 1\n  fi\ndone < "$source/payload-paths"' \
    -e '/^%files$/c %filetriggerun -n uke-control -P 2000000 -- /usr/bin/waydroid /usr/share/selinux/targeted/waydroid.pp\nif [ "$2" -eq 0 ]; then %{_libexecdir}/uke-control/waydroid-policy-refresh remove || exit $?; fi\n\n%transfiletriggerin -n uke-control -P 85000 -- /usr/bin/waydroid /usr/share/selinux/targeted/waydroid.pp /usr/libexec/uke-control/waydroid-policy-refresh\n%{_libexecdir}/uke-control/waydroid-policy-refresh || exit $?\n\n%postuntrans -n uke-control\nif [ ! -f %{_datadir}/selinux/packages/uke_waydroid_binder.cil ] && [ -x /usr/bin/semodule ]; then\n    modules=$(/usr/bin/semodule --list-modules=full) || exit $?\n    if printf "%%s\\n" "$modules" | awk '\''$1 == 400 && $2 == "uke_waydroid_binder" { found=1 } END { exit !found }'\''; then\n        /usr/bin/semodule -X 400 -r uke_waydroid_binder || exit $?\n    fi\nfi\n\n%files -f %{_builddir}/media-runtime/rpm-files' \
    "$spec"
change='- Consolidate the existing Waydroid and O82 factory interfaces.'
if [[ $version == "$old_version" ]]; then
    sed -i "/^\* .* - $version-1\$/a $change" "$spec"
else
    sed -i "/^%changelog\$/a * Thu Dec 03 2026 Uke Linux Maintainers - $version-1\n$change" "$spec"
fi
[[ $(rpmspec --target aarch64 --define 'dist .fc46' -q --qf '%{NAME}-%{VERSION}-%{RELEASE}' "$spec") == uke-control-"$version"-1.fc46 ]]
mv -T -- "$work/sources" "$output"
