#!/usr/bin/bash
# Installed as a system service. No DNF transactions, package removals or boot changes.
set -Eeuo pipefail
umask 077
export LC_ALL=C
stable=copr:copr.fedorainfracloud.org:mcc45tr:uke-linux
testing=$stable-test
url=https://download.copr.fedorainfracloud.org/results/mcc45tr/uke-linux
fingerprint=30DFB81A724CE0762F9DF77F844A293E5068FAFE

# Only exact managed sections, including the image alias with its matching URL.
filter_repo() {
    local override=0
    if [[ $1 == */repos.override.d/*.repo ]]; then override=1; fi
    awk -v override="$override" -v old="$testing" -v main="$stable" -v base="$url" '
    function emit() {
        if (id == main "-unstable" || id == "uke-linux-unstable" || index(address,base "-unstable/")==1) {
            if (!disabled) exit 42
            printf "%s",section
        } else if (id == old || id == "uke-linux-test" ||
            (id == "uke-selected" && index(address,base "-test/fedora-")==1)) {
            if (!address && !override) exit 42
            if (address && index(address,base "-test/fedora-")!=1) exit 42
        } else if (id == main || id == "uke-linux" ||
                   (id == "uke-selected" && index(address,base "/fedora-")==1)) {
            if (!address && !override) exit 42
            if (address && index(address,base "/fedora-")!=1) exit 42
        } else if (index(address,base "-test/")==1 || index(address,base "/")==1) exit 42
        else printf "%s",section
    }
    /^[[:space:]]*\[/ {
        emit(); disabled=0; section=""; address=""; id=$0
        sub(/^[[:space:]]*\[/,"",id); sub(/\][[:space:]]*$/,"",id)
    }
    /^[[:space:]]*enabled[[:space:]]*=/ { disabled=($0 ~ /=[[:space:]]*(0|false|no)[[:space:]]*$/) }
    /^[[:space:]]*baseurl[[:space:]]*=/ {
        if (address && (id==old || id==main || id=="uke-selected")) exit 42
        address=$0; sub(/^[[:space:]]*baseurl[[:space:]]*=[[:space:]]*/,"",address)
    }
    { section=section $0 ORS }
    END { emit() }' "$1"
}

verify_stable() {
    local key=$1/pubkey.gpg rpm=$1/probe.rpm
    local -a fetch=(curl --location --proto-redir '=https' --fail --silent --show-error --proto '=https' --max-time 45 --max-filesize 1048576)
    "${fetch[@]}" "$url/pubkey.gpg" -o "$key"
    mkdir -m700 "$1/db"
    [[ $(gpg --batch --homedir "$1/db" --show-keys --with-colons "$key" |
        awk -F: '$1=="pub"{p=1} $1=="fpr" && p{print $10;p=0}') == "$fingerprint" ]]
    "${fetch[@]}" "$url/fedora-rawhide-aarch64/repodata/repomd.xml" -o "$1/metadata"
    grep -q 'type="primary"' "$1/metadata"
    "${fetch[@]}" "$url/fedora-rawhide-aarch64/Packages/u/uke-core-meta-1.0.7-26.fc46.aarch64.rpm" -o "$rpm"
    echo "0a8d710ff4ee04242a33b46b59279ea99a750d100a070c30a554b52624acc105  $rpm" | sha256sum -c --strict
    rpmkeys --dbpath "$1/db" --import "$key"
    rpmkeys --dbpath "$1/db" -K "$rpm" | grep -F 'digests signatures OK'
}

publish_file() {
    local tmp
    tmp=$(mktemp "${2%/*}/.uke-transition.XXXXXXXX")
    install -m644 "$1" "$tmp"
    if [[ -e $2 ]]; then
        chmod --reference="$2" "$tmp"
        chown --reference="$2" "$tmp"
    fi
    sync -f "$tmp"
    mv -T "$tmp" "$2"
    restorecon "$2"
    sync -f "$2"
}

migrate() {
    local work=$2 state=$1/var/lib/uke-control config=$1/etc/uke-control/channel
    local repo=$1/etc/yum.repos.d override=$1/etc/dnf/repos.override.d file i=0 active
    local key=$1/etc/pki/rpm-gpg/RPM-GPG-KEY-uke-stable dest=$repo/uke-testing-transition.repo
    local -a files=()
    local journal=$state/channel-operation
    [[ ! -e $state/channel-pending && ! -e $state/channel-operation.new && ! -L $journal ]]
    if [[ -e $journal ]]; then
        [[ -f $journal && $(stat -c %u:%h "$journal") == 0:1 ]]
        [[ $(grep '^phase=' "$journal") == phase=complete ]]
    fi
    [[ -f $config && ! -L $config ]]
    [[ $(stat -c %u:%h "$config") == 0:1 ]]
    active=$(cat "$config")
    case $active in test|testing) ;; stable|unstable|dev) return 0;; *) return 1;; esac
    for file in "$repo"/*.repo "$override"/*.repo; do
        [[ ! -L $file ]]
        [[ -e $file ]] || continue
        [[ -f $file && $(stat -c %u:%h "$file") == 0:1 ]]
        [[ $file != "$dest" ]] || continue
        filter_repo "$file" > "$work/filtered"
        if ! cmp -s "$work/filtered" "$file"; then
            files+=("$file")
            mv "$work/filtered" "$work/file-$i"
            ((++i))
        fi
    done
    [[ ! -L $key && ! -L $dest ]]
    [[ ! -e $key ]] || cmp "$key" "$work/pubkey.gpg"
    cat > "$work/stable" <<REPO
[$stable]
name=Uke Stable
baseurl=$url/fedora-rawhide-\$basearch/
enabled=1
gpgcheck=1
pkg_gpgcheck=1
sslverify=1
gpgkey=file:///etc/pki/rpm-gpg/RPM-GPG-KEY-uke-stable
skip_if_unavailable=0
priority=1
REPO
    [[ ! -e $dest ]] || cmp "$dest" "$work/stable"
    publish_file "$work/pubkey.gpg" "$key"
    publish_file "$work/stable" "$dest"
    for i in "${!files[@]}"; do
        file=${files[i]}
        if grep -q '[^[:space:]]' "$work/file-$i"; then
            publish_file "$work/file-$i" "$file"
        else
            rm -- "$file"
            sync -f "${file%/*}"
        fi
    done
    # Keep the receipt intact for audit. Legacy Control reads the completed
    # operation on every query, even after the pending flag has gone.
    if [[ -f $journal ]] && grep -Eq '^channel=test(ing)?$' "$journal"; then
        [[ ! -e $journal.testing && ! -L $journal.testing ]]
        mv -T "$journal" "$journal.testing"
        sync -f "$state"
    fi
    printf 'stable\n' > "$work/channel"
    publish_file "$work/channel" "$config"
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    [[ $EUID == 0 && $(uname -m) == aarch64 ]]
    [[ -f /etc/uke-control/channel ]] || exit 0
    grep -Eq '^test(ing)?$' /etc/uke-control/channel || exit 0
    grep -qx 'ID=fedora' /etc/os-release
    grep -Eq '^VERSION_ID="?46"?$' /etc/os-release && grep -ixq 'REDHAT_SUPPORT_PRODUCT_VERSION=rawhide' /etc/os-release ||
        { echo 'No verified Stable transition package for this Fedora target.' >&2; exit 1; }
    work=$(mktemp -d /run/uke-transition.XXXXXXXX)
    trap 'rm -rf "$work"' EXIT
    verify_stable "$work"
    exec 8<>/var/lib/dnf/system-repo.lock
    flock --fcntl -w 120 8
    migrate '' "$work"
fi
