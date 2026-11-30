#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

[[ $# == 1 && -d $1 && $(realpath -e -- "$1") != / ]]
source_dir=$(dirname -- "$(realpath -e -- "$0")")
(
    cd -- "$1"
    sha256sum --check --strict "$source_dir/parent.sha256"
    install -Dm644 "$source_dir/99-uke-speaker-discovery.rules" usr/lib/udev/rules.d/99-uke-speaker-discovery.rules
    install -Dm644 "$source_dir/uke-speaker-discovery@.service" usr/lib/systemd/system/uke-speaker-discovery@.service
    install -Dm755 "$source_dir/uke-speaker-discovery" usr/libexec/uke-control/uke-speaker-discovery
)
