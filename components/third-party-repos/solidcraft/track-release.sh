#!/usr/bin/env bash
set -Eeuo pipefail
export LC_ALL=C TZ=UTC
umask 077

component=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
project=mcc45tr/uke-linux-dev
target=fedora-rawhide-aarch64
api=https://copr.fedorainfracloud.org/api_3
selector='ownername=mcc45tr&projectname=uke-linux-dev&packagename=solidcraft'
archive=${UKE_COPR_RPMS:?Set UKE_COPR_RPMS to the shared copr-rpms directory}
mode=${1:---submit}
[[ $# -le 1 && ( $mode == --submit || $mode == --prepare-only ) ]]
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
copr=(copr-cli)
if [[ -n ${COPR_BUILD_CONFIG:-} ]]; then
    printf '%s\n' "$COPR_BUILD_CONFIG" > "$work/copr"
    unset COPR_BUILD_CONFIG
    copr+=(--config "$work/copr")
fi

get_json() {
    curl --disable --fail --silent --show-error --location --proto '=https' \
        --proto-redir '=https' --retry 2 --max-time 40 --max-filesize 1048576 "$1"
}

release=$(get_json https://api.github.com/repos/tangency-labs/solidcraft/releases/latest)
version=$(jq -er 'select(.draft == false and .prerelease == false) | .tag_name |
    capture("^v(?<version>[0-9]+\\.[0-9]+\\.[0-9]+)$").version' <<< "$release")
asset="solidcraft-$version-linux-aarch64.rpm"
digest=$(jq -er --arg asset "$asset" '
    [.assets[] | select(.name == $asset and .state == "uploaded")] |
    select(length == 1) | .[0].digest | capture("^sha256:(?<value>[0-9a-f]{64})$").value' <<< "$release")
SOURCE_DATE_EPOCH=$(jq -er '.published_at | fromdateiso8601' <<< "$release")
[[ $SOURCE_DATE_EPOCH =~ ^[0-9]{10}$ ]]
export SOURCE_DATE_EPOCH

# Never edit the producer or start a custom source project on failure.
latest_build() {
    get_json "$api/build/list?$selector&limit=1&order=id&order_type=DESC" |
        jq -er --arg target "$target" '
            .items | select(length==1) | .[0] |
            select(.ownername=="mcc45tr" and .projectname=="uke-linux-dev" and
                .source_package.name=="solidcraft" and .chroots==[$target]) |
            [.id,.state,.source_package.version] | @tsv'
}
if [[ $mode == --submit ]]; then
    package=$("${copr[@]}" get-package --name solidcraft --with-latest-build \
        --with-latest-succeeded-build --output-format json "$project")
    previous=$(latest_build)
    read -r last_id state last_version <<< "$previous"
    published=$(jq -er --argjson id "$last_id" --arg target "$target" '
        select(.name=="solidcraft" and .ownername=="mcc45tr" and .projectname=="uke-linux-dev"
            and .source_type=="upload" and .auto_rebuild==false and .latest_build.id==$id)
        | .latest_succeeded_build
        | select(.source_package.name=="solidcraft" and .state=="succeeded" and .chroots==[$target])
        | .source_package.version | split("-")[0]' <<< "$package")
    [[ $published =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
    if [[ $(printf '%s\n' "$published" "$version" | sort -V | tail -1) == "$published" ]]; then
        echo "Dev already has SolidCraft $published. Upstream stable is $version."
        exit 0
    fi
    case "$state" in
        succeeded) ;;
        failed|canceled|cancelled|skipped)
            if [[ ${RETRY_FAILED:-false} != true ]]; then
                echo "Review failed SolidCraft build $last_id before retrying." >&2
                exit 1
            fi ;;
        *) echo "SolidCraft build $last_id is $state."; exit 0 ;;
    esac
fi

bash "$component/prepare-source.sh" "$version" "$digest" "$work/SOURCES" "${SOLIDCRAFT_CACHE:-}"
mkdir -p -- "$work/SPECS" "$work/SRPMS" "$archive"
mv "$work/SOURCES/solidcraft.spec" "$work/SPECS/"
touch -d "@$SOURCE_DATE_EPOCH" "$work/SOURCES/$asset" "$work/SPECS/solidcraft.spec"
(cd "$work" && rpmbuild -bs --target aarch64 --define '_topdir .' --define 'dist .fc46' \
    --define '_buildhost uke-copr-source' --define 'use_source_date_epoch_as_buildtime 1' \
    --define 'source_date_epoch_from_changelog 0' SPECS/solidcraft.spec)
name="solidcraft-$version-1.uke.fc46.src.rpm"
srpm="$archive/$name"
# The expanded spec is part of the SRPM header. Keep builder paths out.
rpm -qp --qf '%{SPEC}' "$work/SRPMS/$name" >"$work/expanded"
grep -Fq 'Name:           solidcraft' "$work/expanded"
if grep -Fq "$work" "$work/expanded"; then exit 1; fi
[[ ! -L $srpm ]]
if [[ ! -e $srpm ]]; then cp --no-clobber -- "$work/SRPMS/$name" "$srpm"; fi
cmp "$work/SRPMS/$name" "$srpm"
test "$(rpm -qp --qf '%{NAME}-%{VERSION}-%{RELEASE}.%{ARCH}' "$srpm")" = "solidcraft-$version-1.uke.fc46.aarch64"
rpm -qp --dump "$srpm" | awk -v file="$asset" -v hash="$digest" '
    $1==file && $4==hash {good++}
    END{exit NR!=2 || good!=1}'
sha256sum "$srpm"
if [[ $mode == --prepare-only ]]; then exit 0; fi
test "$(latest_build)" = "$previous"
"${copr[@]}" build --nowait -r "$target" "$project" "$srpm" | tee "$work/submitted"
id=$(sed -nE 's/^Created builds: ([0-9]+)$/\1/p' "$work/submitted")
[[ $id =~ ^[0-9]+$ ]]
echo "Tracking SolidCraft $version build $id."
while :; do
    sleep 300
    build=$(get_json "$api/build/$id")
    state=$(jq -er --argjson id "$id" --arg target "$target" '
        select(.id==$id and .ownername=="mcc45tr" and .projectname=="uke-linux-dev" and
          .chroots==[$target]) | .state' <<< "$build")
    echo "SolidCraft build $id is $state."
    case "$state" in
        succeeded)
            jq -e --arg evr "$version-1.uke" '.source_package.name=="solidcraft" and
                .source_package.version==$evr' <<< "$build" >/dev/null
            exit 0 ;;
        failed|skipped|canceled|cancelled) exit 1 ;;
    esac
done
