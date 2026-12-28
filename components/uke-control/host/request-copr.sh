#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Manual host use with an existing pinned Dev producer only.
set -Eeuo pipefail
before=${UKE_CONTROL_BEFORE:?Missing previous commit}
commit=${UKE_CONTROL_COMMIT:?Missing validated commit}
family=${UKE_COPR_FAMILY:-uke-core}
project=${UKE_COPR_PROJECT:?Select the Dev project explicitly}
[[ $before =~ ^[a-f0-9]{40}$ && $commit =~ ^[a-f0-9]{40}$ ]]
[[ $family =~ ^uke-(core|hw|power|sensors|extras|additional|metas|camera|sound)$ ]]
[[ $project == uke-linux-dev ]] || { echo 'Family requests require uke-linux-dev.' >&2; exit 1; }
[[ $(git rev-parse HEAD) == "$commit" ]]
empty=$(git hash-object -t tree /dev/null)
base=$before
[[ $before != 0000000000000000000000000000000000000000 ]] || base=$empty
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
map=packaging/families/families.json
pins=packaging/families/source-inputs.json
migrations=packaging/families/migrations.json
native=uke-desktop-packaging/manifests/native-runtime.json
paths=(.copr/Makefile packaging/families/host/compose.sh packaging/families/host/split-spec.awk packaging/families/host/service-rename.sh uke-desktop-packaging/Makefile uke-desktop-packaging/src/native-runtime/prepare-source.sh uke-desktop-packaging/src/native-runtime/power-sensors.awk "$native" "$migrations")
own_paths=()
if git cat-file -e "$commit:$map" 2>/dev/null; then
    git show "$commit:$map" >"$stage/families.json"
    jq -ce --arg f "$family" '.families[]|select(.name==$f)' "$stage/families.json" >"$stage/new.json"
    version=$(jq -er '.version+"-"+((.release // 1)|tostring)' "$stage/new.json")
    mapfile -t watched < <(jq -er '.watch_paths[]' "$stage/new.json")
    paths+=("${watched[@]}")
    own_paths=("${watched[@]}")
    jq -Sc 'del(.watch_paths)' "$stage/new.json" >"$stage/new-policy"
    git show "$commit:$pins" | jq -Sc --arg f "$family" '[.[]|select(.family==$f)|del(.url)]' >"$stage/new-pins"
    if git cat-file -e "$commit:$migrations" 2>/dev/null; then
        git show "$commit:$migrations" | jq -Sc --arg f "$family" '[.[]|select(.family==$f)]' >"$stage/new-migrations"
        if git cat-file -e "$base:$migrations" 2>/dev/null; then
            git show "$base:$migrations" | jq -Sc --arg f "$family" '[.[]|select(.family==$f)]' >"$stage/old-migrations"
        else
            printf '[]\n' >"$stage/old-migrations"
        fi
    fi
    if git cat-file -e "$commit:$native" 2>/dev/null; then
        git show "$commit:$native" | jq -Sc --arg f "$family" '{packages:[.packages[]|select(.family==$f)],build_tools:(if any(.packages[];.family==$f) then .build_tools else null end),baseline:(if $f=="uke-additional" then .baseline else null end)}' >"$stage/new-native"
        if git cat-file -e "$base:$native" 2>/dev/null; then
            git show "$base:$native" | jq -Sc --arg f "$family" '{packages:[.packages[]|select(.family==$f)],build_tools:(if any(.packages[];.family==$f) then .build_tools else null end),baseline:(if $f=="uke-additional" then .baseline else null end)}' >"$stage/old-native"
        fi
    fi
    old=
    if git cat-file -e "$base:$map" 2>/dev/null; then
        git show "$base:$map" | jq -ce --arg f "$family" '.families[]|select(.name==$f)' >"$stage/old.json"
        old=$(jq -er '.version+"-"+((.release // 1)|tostring)' "$stage/old.json")
        jq -Sc 'del(.watch_paths)' "$stage/old.json" >"$stage/old-policy"
        git show "$base:$pins" | jq -Sc --arg f "$family" '[.[]|select(.family==$f)|del(.url)]' >"$stage/old-pins"
    fi
    if [[ $family == uke-core ]]; then
        git show "$commit:uke-control/packaging/uke-control.spec" >"$stage/new.spec"
        [[ $(rpmspec --undefine dist -q --srpm --qf '%{VERSION}-%{RELEASE}' "$stage/new.spec") == "$version" ]] || {
            printf '%s\n' 'Control and its source family must have matching version/release.' >&2; exit 1;
        }
    fi
else
    # Retain the standalone Control admission fixture and older source history.
    [[ $family == uke-core ]]
    paths+=(uke-control/src uke-control/shared uke-control/packaging uke-control/Makefile)
    git show "$commit:uke-control/packaging/uke-control.spec" >"$stage/new.spec"
    version=$(rpmspec --undefine dist -q --srpm --qf '%{VERSION}-%{RELEASE}' "$stage/new.spec")
    old=
    if git cat-file -e "$base:uke-control/packaging/uke-control.spec" 2>/dev/null; then
        git show "$base:uke-control/packaging/uke-control.spec" >"$stage/old.spec"
        old=$(rpmspec --undefine dist -q --srpm --qf '%{VERSION}-%{RELEASE}' "$stage/old.spec")
    fi
fi
[[ $version =~ ^[a-zA-Z0-9._+~^-]+$ ]]
changed=false
own_changed=false
if ! git diff --quiet "$base" "$commit" -- "${paths[@]}"; then changed=true; fi
if ((${#own_paths[@]})) && ! git diff --quiet "$base" "$commit" -- "${own_paths[@]}"; then own_changed=true; fi
if [[ -e $stage/new.json ]]; then
    if [[ ! -e $stage/old.json ]] || ! cmp -s "$stage/new-policy" "$stage/old-policy" || ! cmp -s "$stage/new-pins" "$stage/old-pins"; then changed=true; own_changed=true; fi
    if [[ -e $stage/new-native ]] && { [[ ! -e $stage/old-native ]] || ! cmp -s "$stage/new-native" "$stage/old-native"; }; then changed=true; own_changed=true; fi
    if [[ -e $stage/new-migrations ]] && ! cmp -s "$stage/new-migrations" "$stage/old-migrations"; then changed=true; own_changed=true; fi
fi
if [[ $changed == false ]]; then
    printf 'No %s package input change; no build requested.\n' "$family"; exit 0
fi
if [[ $version == "$old" ]]; then
    # Shared generator maintenance selects affected families through revision bumps.
    if [[ -e $stage/new.json && $own_changed == false ]]; then
        printf '%s: shared tooling changed without a family revision; no build requested.\n' "$family"; exit 0
    fi
    printf '%s inputs changed without a version/release bump; refusing a same-NEVRA rebuild.\n' "$family" >&2; exit 1
fi
if [[ -n $old ]]; then
    [[ $old =~ ^[a-zA-Z0-9._+~^-]+$ ]]
    [[ $(rpm --eval "%{lua: print(rpm.vercmp('$version', '$old'))}") == 1 ]] || {
        printf '%s\n' 'Published package revisions must increase, including source reverts.' >&2; exit 1;
    }
fi
git fetch --quiet origin main
for path in "${paths[@]}" "$map" "$pins"; do
    current=$(git rev-parse --verify "$commit:$path" 2>/dev/null || true)
    latest=$(git rev-parse --verify "origin/main:$path" 2>/dev/null || true)
    if [[ $current != "$latest" ]]; then
        printf '%s\n' 'The package source advanced after validation; its newer validation must submit it.'; exit 0
    fi
done
url="https://copr.fedorainfracloud.org/api_3/build/list?ownername=mcc45tr&projectname=$project&packagename=$family&limit=100"
curl -q --fail --silent --show-error --proto '=https' --max-time 30 "$url" >"$stage/builds.json"
# A failed query or an unknown result cannot establish that no job exists.
decision=$(jq -er --arg project "$project" --arg family "$family" --arg version "$version" '
    def active: .state | IN("running","pending","starting","importing","waiting");
    def published: .state | IN("succeeded","forked");
    .items | select(type=="array" and length<=100) |
    select(all(.[];
        .ownername=="mcc45tr" and .projectname==$project and
        (.source_package==null or .source_package.name==$family) and
        (active or (.state | IN("failed","canceled","skipped")) or
         (published and (.source_package.version | type=="string" and length>0))))) |
    if any(.[]; active or (published and
        (.source_package.version | .==$version or startswith($version+"."))))
    then "skip" else "review" end
' "$stage/builds.json")
if [[ $decision == skip ]]; then
    printf '%s: an active build or published release already exists; no duplicate requested.\n' "$family"; exit 0
fi
[[ $decision == review ]]
hook=${COPR_SUPPORT_BUILD_HOOK_BASE:?Missing project build hook}
# An SCM pin and a build list cannot establish the destination of a custom hook.
[[ $hook =~ ^https://copr[.]fedorainfracloud[.]org/webhooks/custom/([1-9][0-9]*)/[a-zA-Z0-9_-]+/?$ ]]
project_id=${BASH_REMATCH[1]}
curl -q --fail --silent --show-error --proto '=https' --max-time 30 \
    "https://copr.fedorainfracloud.org/api_3/project/?ownername=mcc45tr&projectname=$project" >"$stage/project.json"
jq -e --arg project "$project" --arg id "$project_id" '
    .ownername=="mcc45tr" and .name==$project and (.id|tostring)==$id
' "$stage/project.json" >/dev/null
# Custom SCM webhooks use the remote package's configured ref, not POST data.
curl -q --fail --silent --show-error --proto '=https' --max-time 30 \
    "https://copr.fedorainfracloud.org/api_3/package?ownername=mcc45tr&projectname=$project&packagename=$family" >"$stage/source.json"
jq -e --arg commit "$commit" --arg project "$project" --arg family "$family" '
    .ownername=="mcc45tr" and .projectname==$project and .name==$family and .auto_rebuild==false and
    .source_type=="scm" and .source_dict.type=="git" and
    .source_dict.clone_url=="https://github.com/MCC45TR/uke-linux-hardware-support.git" and
    .source_dict.committish==$commit
' "$stage/source.json" >/dev/null || {
    printf '%s\n' 'The Dev producer must match the approved package and commit with automatic rebuilding disabled.' >&2
    exit 1
}
# A failed POST may already have allocated a build. Never retry it automatically.
if ! response=$(printf 'url = "%s/%s/"\n' "${hook%/}" "$family" |
        curl -q --fail --silent --show-error --proto '=https' --max-time 45 -X POST --config -); then
    printf '%s\n' 'Build request outcome is unknown; inspect COPR before retrying validation.' >&2; exit 1
fi
[[ $response =~ ^[0-9]+$ ]] || { printf '%s\n' 'Unexpected build receipt; inspect COPR before retrying.' >&2; exit 1; }
printf 'Requested %s %s in %s as COPR build %s after validation.\n' "$family" "$version" "$project" "$response"
