#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail

launcher=$(realpath -- "$1")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export HOME=$work/home XDG_CACHE_HOME=$work/cache
export XDG_DATA_HOME=$work/data
export MESA_DISK_CACHE_SINGLE_FILE=1
mkdir -p -- "$HOME" "$work/bin" "$work/unrelated"

if "$launcher" --size-mib 0100 native test -- true ||
   "$launcher" --size-mib 1025 native test -- true ||
   "$launcher" native ../bad -- true ||
   "$launcher" native empty -- ||
   "$launcher" flatpak org.example.App/other --; then
    printf 'Invalid launch parameters were accepted\n' >&2
    exit 1
fi

native_profile=$XDG_CACHE_HOME/uke-shader-cache/example
test "$("$launcher" --stats --size-mib 32 native example -- bash -c '
    printf "%s\n" "$MESA_SHADER_CACHE_DIR" "$MESA_SHADER_CACHE_MAX_SIZE" \
        "$MESA_SHADER_CACHE_DISABLE" "$MESA_SHADER_CACHE_SHOW_STATS" \
        "$MESA_DISK_CACHE_SINGLE_FILE" "$MESA_DISK_CACHE_DATABASE" "$@"
' _ 'two words' 'literal=*')" = "$(printf '%s\n' "$native_profile" 32M false true 0 1 'two words' 'literal=*')"
test "$(stat -c %a -- "$native_profile")" = 700
touch -- "$native_profile/retained"
"$launcher" native example -- test -f "$native_profile/retained"
test "$("$launcher" native second -- printenv MESA_SHADER_CACHE_DIR)" = "$XDG_CACHE_HOME/uke-shader-cache/second"
test "$(XDG_CACHE_HOME=relative "$launcher" native home -- printenv MESA_SHADER_CACHE_DIR)" = "$HOME/.cache/uke-shader-cache/home"

if "$launcher" native example -- bash -c 'exit 37'; then
    exit 1
else
    test "$?" = 37
fi

test "$("$launcher" --bypass native bypass -- printenv MESA_SHADER_CACHE_DISABLE)" = true
test ! -e "$XDG_CACHE_HOME/uke-shader-cache/bypass"
ln -s -- "$work/unrelated" "$XDG_CACHE_HOME/uke-shader-cache/symlink"
test "$("$launcher" native symlink -- printenv MESA_SHADER_CACHE_DISABLE)" = true
test -L "$XDG_CACHE_HOME/uke-shader-cache/symlink"
test -z "$(ls -A -- "$work/unrelated")"

entry=$("$launcher" --size-mib 24 shortcut native MenuDemo -- /usr/bin/cat 'two words' '15%')
test -f "$entry"
test "$(stat -c %a -- "$entry")" = 600
test ! -e "$XDG_CACHE_HOME/uke-shader-cache/MenuDemo"
grep -Fxq 'DBusActivatable=false' "$entry"
grep -Fxq 'Exec=/usr/bin/uke-shader-cache "--size-mib" "24" "native" "MenuDemo" "--" "/usr/bin/cat" "two words" "15%%"' "$entry"
before=$(sha256sum -- "$entry")
if "$launcher" --size-mib 64 shortcut native MenuDemo -- /usr/bin/cat ||
   "$launcher" shortcut native Relative -- cat ||
   "$launcher" shortcut native WithNewline -- /usr/bin/cat $'bad\nExec=anything' ||
   "$launcher" shortcut unknown Test -- /usr/bin/cat; then
    printf 'Invalid shortcut or replacement was accepted\n' >&2
    exit 1
fi
test "$(sha256sum -- "$entry")" = "$before"
shopt -s nullglob
temporary=("$XDG_DATA_HOME/applications"/.uke-shader-cache.*)
test "${#temporary[@]}" = 0

cat > "$work/bin/flatpak" <<'EOF'
#!/usr/bin/bash
if [[ $1 == info ]]; then
    if [[ ${2-} == --show-ref ]]; then
        [[ $# == 5 && $3 == -- && $4 == org.example.App ]] || exit 1
        case $5 in
            stable|beta) printf 'app/%s/x86_64/%s\n' "$4" "$5" ;;
            invalid-ref) printf 'runtime/%s/../%s\n' "$4" "$5" ;;
            *) exit 1 ;;
        esac
        exit
    fi
    [[ $# == 2 && $2 == org.example.App ]]
    exit
fi
printf '%s\n' "$@"
EOF
chmod +x "$work/bin/flatpak"
export PATH="$work/bin:$PATH"
flatpak_profile=$HOME/.var/app/org.example.App/cache/uke-shader-cache
entry=$("$launcher" shortcut flatpak org.example.App -- --option 'two words')
test ! -e "$flatpak_profile"
grep -Fxq 'Icon=org.example.App' "$entry"
grep -Fxq 'Exec=/usr/bin/uke-shader-cache "--size-mib" "128" "flatpak" "org.example.App" "--" "--option" "two words"' "$entry"
if "$launcher" shortcut flatpak org.example.Missing --; then
    printf 'Shortcut of an uninstalled Flatpak was accepted\n' >&2
    exit 1
fi
test "$("$launcher" --stats flatpak org.example.App -- --example 'two words')" = "$(printf '%s\n' \
    run --env=MESA_SHADER_CACHE_DISABLE=false --env=MESA_SHADER_CACHE_SHOW_STATS=true \
    "--env=MESA_SHADER_CACHE_DIR=$flatpak_profile" --env=MESA_SHADER_CACHE_MAX_SIZE=128M \
    --env=MESA_DISK_CACHE_SINGLE_FILE=0 --env=MESA_DISK_CACHE_DATABASE=1 org.example.App --example 'two words')"
test "$(stat -c %a -- "$flatpak_profile")" = 700
test "$("$launcher" --bypass flatpak org.example.Other --)" = "$(printf '%s\n' \
    run --env=MESA_SHADER_CACHE_DISABLE=true --env=MESA_SHADER_CACHE_SHOW_STATS=false org.example.Other)"
test ! -e "$HOME/.var/app/org.example.Other"

legacy_entry=$entry
for branch in stable beta; do
    branch_entry=$("$launcher" --size-mib 36 --branch "$branch" shortcut flatpak org.example.App --)
    [[ $branch_entry != "$legacy_entry" && $branch_entry != "${previous_entry-}" ]]
    previous_entry=$branch_entry
    grep -Fxq "Name=org.example.App (Mesa cache, $branch)" "$branch_entry"
    grep -Fxq "Exec=/usr/bin/uke-shader-cache \"--size-mib\" \"36\" \"--branch\" \"$branch\" \"flatpak\" \"org.example.App\" \"--\"" "$branch_entry"
    cache_directory=$flatpak_profile.x86_64/$branch
    test ! -e "$cache_directory"
    test "$("$launcher" --branch "$branch" flatpak org.example.App -- --example 'three words')" = "$(printf '%s\n' \
        run --env=MESA_SHADER_CACHE_DISABLE=false --env=MESA_SHADER_CACHE_SHOW_STATS=false \
        "--env=MESA_SHADER_CACHE_DIR=$cache_directory" --env=MESA_SHADER_CACHE_MAX_SIZE=128M \
        --env=MESA_DISK_CACHE_SINGLE_FILE=0 --env=MESA_DISK_CACHE_DATABASE=1 "app/org.example.App/x86_64/$branch" --example 'three words')"
    test "$(stat -c %a -- "$cache_directory")" = 700
done
test "$("$launcher" --bypass --branch beta flatpak org.example.App --)" = "$(printf '%s\n' \
    run --env=MESA_SHADER_CACHE_DISABLE=true --env=MESA_SHADER_CACHE_SHOW_STATS=false app/org.example.App/x86_64/beta)"
if "$launcher" --branch ../bad flatpak org.example.App -- ||
   "$launcher" --branch stable native Example -- /usr/bin/cat ||
   "$launcher" --branch missing flatpak org.example.App -- ||
   "$launcher" --branch missing shortcut flatpak org.example.App -- ||
   "$launcher" --branch invalid-ref flatpak org.example.App --; then
    printf 'Invalid Flatpak branch request was accepted\n' >&2
    exit 1
fi
test ! -e "$flatpak_profile.x86_64/missing"
