#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail

launcher=$(realpath -- "$1")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export HOME=$work/home XDG_CACHE_HOME=$work/cache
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

cat > "$work/bin/flatpak" <<'EOF'
#!/usr/bin/bash
printf '%s\n' "$@"
EOF
chmod +x "$work/bin/flatpak"
export PATH="$work/bin:$PATH"
flatpak_profile=$HOME/.var/app/org.example.App/cache/uke-shader-cache
test "$("$launcher" --stats flatpak org.example.App -- --example 'two words')" = "$(printf '%s\n' \
    run --env=MESA_SHADER_CACHE_DISABLE=false --env=MESA_SHADER_CACHE_SHOW_STATS=true \
    "--env=MESA_SHADER_CACHE_DIR=$flatpak_profile" --env=MESA_SHADER_CACHE_MAX_SIZE=128M \
    --env=MESA_DISK_CACHE_SINGLE_FILE=0 --env=MESA_DISK_CACHE_DATABASE=1 org.example.App --example 'two words')"
test "$(stat -c %a -- "$flatpak_profile")" = 700
test "$("$launcher" --bypass flatpak org.example.Other --)" = "$(printf '%s\n' \
    run --env=MESA_SHADER_CACHE_DISABLE=true --env=MESA_SHADER_CACHE_SHOW_STATS=false org.example.Other)"
test ! -e "$HOME/.var/app/org.example.Other"
