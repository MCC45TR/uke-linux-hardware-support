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
project=uke-linux-unstable
base=uke-mesa-26.3.1-4.fc46.src.rpm
pulp=https://packages.redhat.com/api/pulp-content/public-copr/mcc45tr
results=https://download.copr.fedorainfracloud.org/results/mcc45tr
fetch() {
    curl -fsSL --proto '=https' --proto-redir '=https' --retry 2 --max-time 180 \
        --max-filesize 200000000 -o "$stage/$base" "$1"
}
fetch "$pulp/$project/fedora-rawhide-aarch64/Packages/u/$base" ||
    fetch "$results/$project/fedora-rawhide-aarch64/11473169-uke-mesa/$base"
printf '%s  %s\n' 4b4a29588feae22a883af1b3ff5ba3f97a5b770eb290ca1196ffdd2fdda875c7 "$stage/$base" |
    sha256sum --check --strict
# Extract only the cumulative recipe and regression checks. Mesa itself is
# always taken from the verified Fedora source via the Uke source adapter.
rpm2cpio "$stage/$base" | (cd "$top/SOURCES" && cpio -idm --quiet --no-absolute-filenames \
    ./uke-mesa.spec ./p030-freedreno-egl.patch ./tp10-color.c ./copr.asc ./payload.tsv)
rpmkeys --dbpath "$stage/keydb" --import "$top/SOURCES/copr.asc"
builtins=uke-mesa-libclc22-spirv-0.2.0-7.fc46.aarch64.rpm
install -m644 "references/$builtins" "$top/SOURCES/$builtins"
printf '%s  %s\n' 8f9e1287f4cca65d0abfc75c076698937ae019f1234de747fd36d732551a4abc "$top/SOURCES/$builtins" |
    sha256sum --check --strict
for package in "$stage/$base" "$top/SOURCES/$builtins"; do
    rpmkeys --dbpath "$stage/keydb" --checksig -v "$package" > "$stage/signature"
    grep -Fq 'signature, key fingerprint: 2204a661ea630a5303500085538797e72a3e4eca: OK' "$stage/signature"
done
rpm2cpio "$adapter" | (cd "$stage/adapter" && cpio -idm --quiet --no-absolute-filenames \
    ./uke-mesa.spec "./uke-mesa-$version.tar.xz")
mv "$stage/adapter/uke-mesa-$version.tar.xz" "$top/SOURCES/"
bash scripts/render-bundle.sh "$top" "$stage/adapter/uke-mesa.spec" "$version" "$release"
