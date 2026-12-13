#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail

component=$(cd -- "$(dirname -- "$0")/.." && pwd)
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
mkdir -p "$stage/wine prefix"
touch "$stage/wine prefix/system.reg"
mkdir "$stage/dxvk" "$stage/bad-dxvk"
printf 'MZ%058d\100\000\000\000PE\000\000\144\206%017d\040\013\002fixture' 0 0 > "$stage/dxvk/d3d11.dll"
cp "$stage/dxvk/d3d11.dll" "$stage/dxvk/dxgi.dll"
cp "$stage/dxvk/d3d11.dll" "$stage/bad-dxvk/d3d11.dll"
printf '%s\n' 'invalid PE' > "$stage/bad-dxvk/dxgi.dll"

cat > "$stage/FEX" <<'BASH'
#!/usr/bin/bash
set -eu
[[ $FEX_APP_CONFIG == /usr/share/uke-control/compat/fex-native-vulkan.json ]]
[[ ! -v FEX_THUNKCONFIG && ! -v VK_DRIVER_FILES && ! -v VK_ICD_FILENAMES ]]
if [[ $1 == /usr/bin/bash ]]; then
    if [[ $WINEPREFIX == /fixtures/.uke-wine.*/prefix ]]; then
        [[ $WINEDLLOVERRIDES == 'mscoree,mshtml,winemenubuilder.exe=d' ]]
        [[ ! -v DISPLAY && ! -v WINELOADER && ! -v WINESERVER && ! -v WINEDLLPATH && ! -v WINEARCH ]]
        [[ ! -v BASH_ENV && $2 == --norc && $3 == -c ]]
        exec "$@"
    fi
    [[ $WINEPREFIX == '/fixtures/wine prefix' ]]
    [[ $WINEDLLOVERRIDES == 'd3d11=b;foo=b;d3d11,dxgi=n' ]]
    [[ $WAYLAND_DISPLAY == wayland-test && $DXVK_HUD == devinfo ]]
    [[ ! -v DISPLAY && ! -v WINELOADER && ! -v WINESERVER && ! -v WINEDLLPATH && ! -v WINEARCH ]]
    [[ ! -v BASH_ENV && $2 == --norc && $3 == -c && $4 == 'exec /usr/bin/wine "$@"' ]]
    exec "$@"
else
    [[ $DISPLAY == :99 && $WINEPREFIX == /original && $WINEDLLOVERRIDES == 'd3d11=b;foo=b' ]]
    [[ $WINELOADER == /custom/wine && $WINESERVER == /custom/wineserver ]]
fi
[[ $# == 3 && $1 == '/guest/My Program.exe' && $2 == '--flag' && $3 == 'with space' ]]
exit 37
BASH
cat > "$stage/wine64" <<'BASH'
#!/usr/bin/bash
set -eu
if [[ $1 == wineboot ]]; then
    [[ $# == 2 && $2 == --init ]]
    [[ $PREPARE_RESULT != fail ]] || exit 43
    if [[ $PREPARE_RESULT == race ]]; then
        mkdir '/fixtures/raced prefix'
        stat -c %i '/fixtures/raced prefix' > /fixtures/raced-inode
    fi
    mkdir -p "$WINEPREFIX/drive_c/windows/system32"
    printf '%s\n' '#arch=win64' > "$WINEPREFIX/system.reg"
    printf '%s\n' 'kernel32 fixture' > "$WINEPREFIX/drive_c/windows/system32/kernel32.dll"
    exit 0
fi
[[ $# == 3 && $1 == '/guest/My Program.exe' && $2 == '--flag' && $3 == 'with space' ]]
exit 37
BASH
cat > "$stage/wineserver" <<'BASH'
#!/usr/bin/bash
[[ $# == 1 && ( $1 == --kill || $1 == --wait ) ]]
BASH
chmod +x "$stage/FEX" "$stage/wine64" "$stage/wineserver"

launch() {
    local tool
    local -a tool_mounts=()
    for tool in cp grep mkdir mktemp mv od rm stat timeout; do
        tool_mounts+=(--ro-bind "/usr/bin/$tool" "/usr/bin/$tool")
    done
    bwrap --tmpfs / --unshare-net --unshare-pid --die-with-parent \
        --ro-bind /usr/lib64 /usr/lib64 --symlink usr/lib64 /lib64 \
        --ro-bind /usr/bin/bash /usr/bin/bash --proc /proc --dev /dev \
        --ro-bind "$component/src/uke-fex-vulkan" /usr/bin/uke-fex-vulkan \
        --ro-bind "$component/src/fex-native-vulkan.json" /usr/share/uke-control/compat/fex-native-vulkan.json \
        --ro-bind "$stage/FEX" /usr/bin/FEX --bind "$stage" /fixtures \
        --ro-bind "$stage/wineserver" /usr/bin/wineserver "${tool_mounts[@]}" \
        --ro-bind "$stage/wine64" /usr/bin/wine64 --symlink /usr/bin/wine64 /etc/alternatives/wine \
        --symlink /etc/alternatives/wine /usr/bin/wine \
        --clearenv --setenv PREPARE_RESULT "$prepare_result" --setenv PATH /usr/bin \
        --setenv LC_ALL C --setenv DISPLAY :99 --setenv WAYLAND_DISPLAY "$wayland" \
        --setenv WINEPREFIX /original --setenv WINEDLLOVERRIDES 'd3d11=b;foo=b' \
        --setenv WINELOADER /custom/wine --setenv WINESERVER /custom/wineserver \
        --setenv WINEDLLPATH /custom/lib --setenv WINEARCH win32 --setenv DXVK_HUD devinfo \
        --setenv FEX_APP_CONFIG /original.json --setenv FEX_THUNKCONFIG /original.json \
        --setenv VK_DRIVER_FILES /original.json --setenv VK_ICD_FILENAMES /original.json \
        -- /usr/bin/uke-fex-vulkan "$@"
}

expect_exit() {
    local expected=$1 result=0
    shift
    launch "$@" || result=$?
    [[ $result == "$expected" ]]
}

wayland=wayland-test
prepare_result=ok
args=('/guest/My Program.exe' --flag 'with space')
expect_exit 37 -- "${args[@]}"
expect_exit 37 --wine-d3d11 '/fixtures/wine prefix' -- "${args[@]}"
expect_exit 64 --wine-d3d11 relative -- "${args[@]}"
expect_exit 66 --wine-d3d11 /fixtures/missing -- "${args[@]}"
expect_exit 0 --wine-prepare '/fixtures/new prefix' /fixtures/dxvk
for dll in d3d11.dll dxgi.dll; do
    cmp "$stage/dxvk/$dll" "$stage/new prefix/drive_c/windows/system32/$dll"
done
expect_exit 73 --wine-prepare '/fixtures/new prefix' /fixtures/dxvk
cmp "$stage/dxvk/dxgi.dll" "$stage/new prefix/drive_c/windows/system32/dxgi.dll"
expect_exit 65 --wine-prepare '/fixtures/invalid pair' /fixtures/bad-dxvk
[[ ! -e "$stage/invalid pair" ]]
prepare_result=fail
expect_exit 43 --wine-prepare '/fixtures/failed init' /fixtures/dxvk
[[ ! -e "$stage/failed init" ]]
prepare_result=race
expect_exit 1 --wine-prepare '/fixtures/raced prefix' /fixtures/dxvk
[[ $(stat -c %i "$stage/raced prefix") == "$(cat "$stage/raced-inode")" && ! -e "$stage/raced prefix/system.reg" ]]
shopt -s nullglob
staging=("$stage"/.uke-wine.*)
[[ ${#staging[@]} == 0 ]]
wayland=
expect_exit 69 --wine-d3d11 '/fixtures/wine prefix' -- "${args[@]}"
