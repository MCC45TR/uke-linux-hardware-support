#!/usr/bin/env bash
# Test the actual source selection, including stale records, without COPR access.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
source scripts/producer.sh
stage=$(mktemp -d)
trap 'rm -r -- "$stage"' EXIT
cp state.json "$stage/state.json"
cd "$stage"
source=$(jq -er .fedora_source state.json)
version=$(jq -er .version state.json)
id=$(jq -er .runtime_id state.json)
evr=$(jq -er .libclc22_evr state.json)
jq -n --argjson id "$id" --arg version "$version" '
  {items:[{id:$id,ownername:"mcc45tr",project_dirname:"uke-linux-dev",
           chroots:["fedora-rawhide-aarch64"],state:"succeeded",
           source_package:{name:"uke-mesa", version:($version+"-3.fc46")}}]}' > list
expect() {
    local expected=$1 result
    shift
    result=$(mesa_decision "$@") || result=error
    [[ $result == "$expected" ]] || { echo "Expected $expected, got $result" >&2; exit 1; }
}
expect current list "$source" "$evr" false
expect build list "$source" "changed" false
expect build list "mesa-26.3.999-1.fc46.src.rpm" "$evr" false
expect error list "mesa-26.2.1-1.fc46.src.rpm" "$evr" false
expect error list "mesa-27.0.0-1.fc46.src.rpm" "$evr" false
for state in failed canceled; do
    jq --arg state "$state" '.items[0].state=$state' list > input
    expect error input "$source" "$evr" false
    expect build input "$source" "$evr" true
done
for change in '.items[0].project_dirname="wrong"' '.items[0].source_package.name="kernel"' \
    '.items[0].chroots=["other"]' '.items[0].state="unknown"' '.items=[]' \
    '.items += [(.items[0]|.id+=1)]'; do
    jq "$change" list > input
    expect error input "$source" "$evr" false
done
jq '.items += [(.items[0]|.id+=1|.state="running"|.source_package.version=null)]' list > input
expect active input "$source" "$evr" false
jq '.items[0].state="pending"' list > input
expect active input "mesa-26.3.999-1.fc46.src.rpm" "$evr" true
echo "Mesa Dev selection checks passed."

# Replay status responses. Never contact the network or wait in this fixture.
sleep() { [[ $1 == 300 ]] || return 1; echo tick >> ticks; }
curl() {
    [[ ${!#} == "https://copr.fedorainfracloud.org/api_3/build/$id" ]] || return 1
    jq -e --argjson n "$(wc -l <ticks)" '.[$n-1]' replies
}
jq '[.items[0] | (.state="running"),(.state="succeeded")]' list > replies
mesa_wait "$id" "$version-3.fc46"
[[ $(wc -l <ticks) == 2 ]]
for change in '.state="failed"' '.state="canceled"' '.project_dirname="wrong"' \
    '.source_package.version="wrong"' '.state="unknown"' '.id+=1'; do
    : >ticks
    jq "[.items[0] | $change]" list > replies
    if mesa_wait "$id" "$version-3.fc46" >/dev/null 2>&1; then exit 1; fi
    [[ $(wc -l <ticks) == 1 ]]
done
echo "Mesa build monitoring checks passed."

# Exercise the Dev list query with a second page and reject overlapping IDs.
curl() {
    [[ ${!#} == *'projectname=uke-linux-dev&packagename=uke-mesa&limit=100&offset='* ]] || return 1
    case ${!#} in
        *offset=0) jq '{meta:{offset:0,limit:100},items:[.items[0] | .id=range(1;101)]}' list ;;
        *offset=100) jq '.meta={offset:100,limit:100}' second ;;
        *) return 1 ;;
    esac
}
cp list second
mesa_builds > pages
jq -e '.items|length==101' pages >/dev/null
expect current pages "$source" "$evr" false
jq '.items[0].id=50' list >second
if mesa_builds >pages; then exit 1; fi
echo "Mesa Dev pagination checks passed."
