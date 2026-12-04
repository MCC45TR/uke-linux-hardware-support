#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
test -s "${UKE_SPAWN_COMPAT_OBJECT:?}"
exec /usr/bin/cc "$@" -Wl,--wrap=posix_spawn_file_actions_addchdir "$UKE_SPAWN_COMPAT_OBJECT"
