#!/usr/bin/env bash
# Assemble one source RPM so no intermediate driver packages reach users.
set -Eeuo pipefail
export LC_ALL=C
source scripts/libclc22.sh
adapter=$1 version=$2 release=$3 stage=$4
[[ $version =~ ^26\.3\.[0-9]+$ && $release =~ ^[1-9][0-9]*\.fc46$ ]] || {
    echo 'Review the combined Mesa recipe before changing the release series.' >&2
    exit 1
}
[[ $(rpm -qp --qf '%{NAME}|%{VERSION}|%{SOURCEPACKAGE}' "$adapter") == "uke-mesa|$version|1" ]]
top=$stage/rpm
mkdir -p "$top"/{SOURCES,SPECS} "$stage/adapter" "$stage/keydb"
# The five build inputs came from signed uke-mesa-26.3.1-4.fc46.src.rpm
# SHA256 4b4a29588feae22a883af1b3ff5ba3f97a5b770eb290ca1196ffdd2fdda875c7.
(cd references/recipe && sha256sum --check --strict ../recipe.sha256)
install -m644 references/recipe/{uke-mesa.spec,p030-freedreno-egl.patch,tp10-color.c,copr.asc,payload.tsv} "$top/SOURCES/"
builtins=uke-mesa-libclc22-spirv-0.2.0-7.fc46.aarch64.rpm
install -m644 "references/$builtins" "$top/SOURCES/$builtins"
verify_libclc22_rpm "$top/SOURCES/$builtins" "$top/SOURCES/copr.asc" "$stage"
rpm2cpio "$adapter" | (cd "$stage/adapter" && cpio -idm --quiet --no-absolute-filenames \
    ./uke-mesa.spec "./uke-mesa-$version.tar.xz")
mv "$stage/adapter/uke-mesa-$version.tar.xz" "$top/SOURCES/"
bash scripts/render-bundle.sh "$top" "$stage/adapter/uke-mesa.spec" "$version" "$release"
