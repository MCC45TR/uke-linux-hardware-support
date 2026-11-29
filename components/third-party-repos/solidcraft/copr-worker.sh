#!/usr/bin/env bash
set -Eeuo pipefail

version=${1:?Expected a stable upstream version}
digest=${2:?Expected the GitHub release asset SHA-256}
revision=${3:?Expected a source revision}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && $digest =~ ^[0-9a-f]{64}$ && $revision =~ ^[0-9a-f]{40}$ ]]

printf '#!/usr/bin/env bash\nset -Eeuo pipefail\nversion=%s\ndigest=%s\nrevision=%s\n' "$version" "$digest" "$revision"
cat <<'SCRIPT'
git init --quiet source
git -C source fetch --quiet --depth 1 https://github.com/MCC45TR/uke-linux-hardware-support.git "$revision"
git -C source checkout --quiet --detach FETCH_HEAD
test "$(git -C source rev-parse HEAD)" = "$revision"
bash source/components/third-party-repos/solidcraft/prepare-source.sh "$version" "$digest" "$PWD/result"
SCRIPT
