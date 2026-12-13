#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.14.0_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=e1d014ce2e6b6a59f859ab96d381962c4cea322651a6b1529fe341305eacba3d
rust_hash=0d9c63c4d16bdc432bbde3321ca9115a4bd0f92f6c698ca1286912a896ec6a2b
epoch=1796256000
printf '%s  %s\n' "$parent_hash" "$parent" | sha256sum -c --strict

work=$(mktemp -d)
packed=
cleanup() {
    find "$work" -xdev -depth -delete
    if [[ -n $packed ]]; then unlink -- "$packed"; fi
}
trap cleanup EXIT
mkdir -p "$work"/{SOURCES,SPECS,SRPMS,archive}
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio -idm --quiet --no-absolute-filenames)
archive=$work/SOURCES/ukectl-rust-startup.tar.xz
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$rust_hash" "$archive" | sha256sum -c --strict
tar -xmJf "$archive" -C "$work/archive"

for change in a51c42bc07745b5441b5bbe63a82b039427ca753 7eec278e6bbacd3298ab5e230a02337fef440c08 \
    f2906e2e11244ac98f8d10cfd9c135d2baaeb1aa
do
    git -C "$component" show --format= --unified=1 "$change" -- ':(top)components/uke-control/ukectl' |
        (cd "$work/archive"; git apply -p3)
done
manifest=$work/archive/ukectl/Cargo.toml
[[ $(grep -Fxc 'version = "3.14.0"' "$manifest") == 1 ]]
sed -i 's/^version = "3[.]14[.]0"$/version = "3.15.0"/' "$manifest"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r updated_hash _ < <(sha256sum "$archive")

(cd "$work/SPECS"; git apply "$component/packaging/psi-background-spec.patch")
for input in src/uke-psi-background.cpp tests/psi-background-test.cpp docs/guides/psi-background.md \
    src/uke-local-ai docs/guides/local-ai.md
do
    dest="$work/SOURCES/${input##*/}"
    [[ ! -e $dest && ! -L $dest ]]
    install -m644 "$component/$input" "$dest"
    touch --date="@$epoch" "$dest"
done

awk -v prior="$rust_hash" -v current="$updated_hash" '
    $1 == "%global" && $2 == "uke_control_version" && $3 == "3.14.0" {
        print "%global uke_control_version 3.15.0"; version++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^Source183: psi-background[.]md$/ {
        print
        print "Source184: uke-local-ai"
        print "Source185: local-ai.md"
        source_ai++; next
    }
    $1 == "install" && $3 == "%{SOURCE183}" {
        print
        print "install -Dpm755 %{SOURCE184} %{buildroot}%{_bindir}/uke-local-ai"
        print "install -Dpm644 %{SOURCE185} %{buildroot}%{_docdir}/uke-control/local-ai.md"
        install_ai++; next
    }
    /^%check$/ {
        print
        print "cmp %{SOURCE184} %{buildroot}%{_bindir}/uke-local-ai"
        print "bash -n %{buildroot}%{_bindir}/uke-local-ai"
        print "%{buildroot}%{_bindir}/uke-local-ai --help | grep -F \"Usage: uke-local-ai\""
        check_ai++; next
    }
    /^%doc %[{]_docdir[}][/]uke-control[/]psi-background[.]md$/ {
        print
        print "%{_bindir}/uke-local-ai"
        print "%doc %{_docdir}/uke-control/local-ai.md"
        files_ai++; next
    }
    /^\* Thu Dec 03 2026 Uke Linux Maintainers - 3[.]14[.]0-1$/ {
        print "* Thu Dec 03 2026 Uke Linux Maintainers - 3.15.0-1"
        print "- Bound CPU PM QoS requests to the lifetime of one workload."
        print "- Protect the desktop with a pressure-aware background scope."
        print "- Serve offline CPU or Vulkan inference over a private Unix socket."
        print "- Admit the fitted paired torch at the existing current limits."
        print "- Feed an explicitly configured USB webcam gadget."
        print ""; changelog++
    }
    { print }
    END { if (version!=1 || source_rust!=1 || source_ai!=1 || install_ai!=1 ||
               check_ai!=1 || files_ai!=1 || changelog!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
touch --date="@$epoch" "$spec" "$archive"

(
    cd "$work"
    rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
        --define 'use_source_date_epoch_as_buildtime 1' --define '_topdir .' SPECS/uke-control.spec
)
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.15.0-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
