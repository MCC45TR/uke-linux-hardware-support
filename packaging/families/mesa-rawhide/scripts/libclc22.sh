#!/usr/bin/env bash
# Sourced by the Rawhide probe and the RPM metadata renderer.
reviewed_libclc22() {
    case "$1" in
        22.1.8-4.fc46|22.1.8-6.fc46) return 0 ;;
        *) echo "Review the LLVM 22 SPIR-V replacement for $1." >&2; return 1 ;;
    esac
}

# Both capabilities and the retirement boundary must move together. Match
# literal RPM lines and reject missing, duplicate or unexpected constraints.
rebind_libclc22() {
    reviewed_libclc22 "$1" || return 1
    awk -v target="$1" '
        BEGIN {
            prefix[1]="Provides: libclc22-spirv = "
            prefix[2]="Provides: libclc22-spirv(aarch-64) = "
            prefix[3]="Obsoletes: libclc22-spirv <= "
        }
        /^(Provides|Obsoletes): libclc22-spirv([ (]|$)/ {
            for (i in prefix) {
                if ($0 == prefix[i] "22.1.8-4.fc46") {
                    count[i]++
                    print prefix[i] target
                    next
                }
            }
            exit 1
        }
        { print }
        END { for (i in prefix) if (count[i] != 1) exit 1 }
    '
}

# Require a matching pair from a single Fedora build before changing the EVR.
libclc22_evr() {
    local dir=$1 name epoch version release source
    local -a rows
    mapfile -t rows < "$dir/libclc22"
    [[ ${#rows[@]} == 1 ]] || return 1
    IFS='|' read -r name epoch version release source <<< "${rows[0]}"
    [[ $name == libclc22 && $epoch == 0 && $source == "libclc22-$version-$release.src.rpm" ]] || return 1
    reviewed_libclc22 "$version-$release" || return 1
    mapfile -t rows < "$dir/libclc22-spirv"
    [[ ${#rows[@]} == 1 && ${rows[0]} == "libclc22-spirv|0|$version|$release|$source" ]] || return 1
    diff -u scripts/libclc22-spirv.files "$dir/libclc22-files" >&2 || return 1
    printf '%s-%s\n' "$version" "$release"
}
