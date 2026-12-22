#!/usr/bin/env bash
# Inputs are the Dev build list and the signed Fedora package selection.
mesa_builds() {
    local offset=0 page count
    local api='https://copr.fedorainfracloud.org/api_3/build/list?ownername=mcc45tr&projectname=uke-linux-dev&packagename=uke-mesa&limit=100'
    while :; do
        page=$(curl -fsS --proto '=https' --max-time 30 "$api&offset=$offset") || return 1
        count=$(jq -er --argjson offset "$offset" '
            select(.meta.offset==$offset and .meta.limit==100)
            | .items | arrays | length | select(.<=100)' <<< "$page") || return 1
        jq -c '.items[] | {id,ownername,project_dirname,chroots,state,
            source_package:(.source_package | {name,version})}' <<< "$page" || return 1
        ((count == 100)) || break
        offset=$((offset + count))
    done | jq -es 'select(length==(unique_by(.id)|length)) | {items:.}'
}

mesa_decision() {
    local list=$1 incoming=$2 clc=$3 retry=$4 previous runtime current status
    previous=$(jq -er .fedora_source state.json) || return 1
    runtime=$(jq -er '.runtime_id | numbers | select(.>0)' state.json) || return 1
    current=$(jq -er .version state.json) || return 1
    [[ $incoming =~ ^mesa-26\.3\.[0-9]+-[1-9][0-9]*\.fc46\.src\.rpm$ &&
       $previous =~ ^mesa-26\.3\.[0-9]+-[1-9][0-9]*\.fc46\.src\.rpm$ &&
       $previous == "mesa-$current-"* ]] || return 1
    status=$(jq -er --argjson id "$runtime" --arg v "$current" '
        .items | select(type=="array" and length>0)
        | select(all(.[]; .ownername=="mcc45tr" and .project_dirname=="uke-linux-dev" and
                  .chroots==["fedora-rawhide-aarch64"] and (.id|type=="number") and
                  (.source_package.name // "uke-mesa")=="uke-mesa"))
        | if any(.[]; .state|IN("pending","starting","importing","waiting","running")) then "active"
          else max_by(.id) | select(.id==$id and .source_package.name=="uke-mesa" and
                (.source_package.version|startswith($v+"-"))) | .state end' "$list") || return 1
    case "$status" in
        active) echo active; return ;;
        succeeded) ;;
        failed|canceled) [[ $retry == true ]] || return 1 ;;
        *) return 1 ;;
    esac
    if [[ $incoming != "$previous" ]]; then
        [[ $(rpm --eval "%{lua: print(rpm.vercmp('${incoming%.src.rpm}', '${previous%.src.rpm}'))}") == 1 ]] || return 1
    elif [[ $status == succeeded && $(jq -er .libclc22_evr state.json) == "$clc" ]]; then
        echo current
        return
    fi
    echo build
}

mesa_wait() {
    local id=$1 expected=$2 state
    [[ $id =~ ^[1-9][0-9]*$ ]] || return 1
    while :; do
        sleep 300
        state=$(curl -fsS --proto '=https' --max-time 30 \
            "https://copr.fedorainfracloud.org/api_3/build/$id" |
            jq -er --argjson id "$id" --arg evr "$expected" '
                select(.id==$id and .ownername=="mcc45tr" and .project_dirname=="uke-linux-dev"
                       and .chroots==["fedora-rawhide-aarch64"])
                | if .state=="succeeded" then select(.source_package.name=="uke-mesa" and
                    .source_package.version==$evr) else . end | .state') || return 1
        printf "Mesa Dev build %s %s\n" "$id" "$state"
        case "$state" in
            succeeded) return 0 ;;
            pending|starting|importing|waiting|running) ;;
            *) return 1 ;;
        esac
    done
}
