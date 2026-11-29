#!/usr/bin/env bash
set -Eeuo pipefail

component=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
revision=$(git -C "$component" rev-parse HEAD)
project=mcc45tr/uke-linux-unstable
side_project=$project:custom:solidcraft
target=fedora-rawhide-aarch64

get_json() {
    curl --fail --silent --show-error --location --proto '=https' \
        --retry 2 --max-time 40 --max-filesize 1048576 "$1"
}

release=$(get_json https://api.github.com/repos/tangency-labs/solidcraft/releases/latest)
version=$(jq -er 'select(.draft == false and .prerelease == false) | .tag_name |
    capture("^v(?<version>[0-9]+\\.[0-9]+\\.[0-9]+)$").version' <<< "$release")
digest=$(jq -er --arg asset "solidcraft-$version-linux-aarch64.rpm" '
    .assets[] | select(.name == $asset and .state == "uploaded") |
    .digest | capture("^sha256:(?<value>[0-9a-f]{64})$").value' <<< "$release")

umask 077
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
copr=(copr-cli)
if [[ -n ${COPR_BUILD_CONFIG:-} ]]; then
    printf '%s\n' "$COPR_BUILD_CONFIG" > "$work/copr"
    unset COPR_BUILD_CONFIG
    copr+=(--config "$work/copr")
fi

package=$("${copr[@]}" get-package --name solidcraft --with-latest-build \
    --with-latest-succeeded-build --output-format json "$project")
published=$(jq -r '.latest_succeeded_build.source_package.version // "" | split("-")[0]' <<< "$package")
if [[ -n $published && $(printf '%s\n' "$published" "$version" | sort -V | tail -n 1) == "$published" ]]; then
    echo "SolidCraft $published is already published. Upstream stable is $version."
    exit 0
fi

last_state=$(jq -r '.latest_build.state // "none"' <<< "$package")
case "$last_state" in
    none|succeeded) ;;
    failed|canceled|skipped)
        last_id=$(jq -er '.latest_build.id' <<< "$package")
        source_config=$(get_json "https://copr.fedorainfracloud.org/api_3/build/source-build-config/$last_id")
        last_script=$(jq -er '.source_dict.script' <<< "$source_config")
        if grep -Fxq "version=$version" <<< "$last_script" && [[ ${RETRY_FAILED:-false} != true ]]; then
            echo "COPR build $last_id for SolidCraft $version ended in $last_state. Review it before retrying." >&2
            exit 1
        fi
        ;;
    *)
        echo "The previous SolidCraft build is $last_state."
        exit 0
        ;;
esac

bash "$component/copr-worker.sh" "$version" "$digest" "$revision" > "$work/worker.sh"
"${copr[@]}" edit-package-custom "$project" --name solidcraft \
    --script "$work/worker.sh" --script-chroot fedora-rawhide-x86_64 \
    --script-builddeps 'bash coreutils curl gawk git rpm sed' --script-resultdir result \
    --webhook-rebuild off
"${copr[@]}" build-package "$side_project" --name solidcraft --nowait --chroot "$target"
