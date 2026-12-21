#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
script=$(realpath "$1")
root=$(realpath "$2")
base=/usr/share/senemos/uke/lockscreen
tmp=$(mktemp -d)
trap 'rm -r -- "$tmp"' EXIT
export HOME=$tmp/home XDG_CONFIG_HOME=$tmp/home/.config
export XDG_DATA_DIRS=/usr/local/share:/usr/share:/opt/site
admin=$tmp/xdg
vendor=$tmp/vendor
panel=$root$base
mkdir -p "$XDG_CONFIG_HOME" "$admin" "$vendor" "$tmp/wallpapers/F45"
ln -s F45 "$tmp/wallpapers/Fedora"
printf 'xiaomi,uke\0qcom,sm7675\0' >"$tmp/compatible"
stock=file:///usr/share/wallpapers/Fedora/
chosen=file://$base/F45/
cat >"$vendor/kscreenlockerrc" <<STOCK
[Greeter]
WallpaperPlugin=org.kde.image

[Greeter][Wallpaper][org.kde.image][General]
Image=$stock
PreviewImage=$stock
STOCK
test -s "$panel/F45/contents/images/3200x3200.png"
test -s "$panel/F45/contents/images_dark/3200x3200.png"
if cmp -s "$panel/F45/contents/"{images,images_dark}/3200x3200.png; then exit 1; else test "$?" -eq 1; fi
jq -e '.KPlugin.License == "CC-BY-SA-4.0"' "$panel/F45/metadata.json" >/dev/null
sh -n "$script"
sed -e "s|^_uke_panel=.*|_uke_panel=$panel|" \
    -e "s|^_uke_kicker=.*|_uke_kicker=$root/usr/share/senemos/uke/kickoff|" \
    -e "s|^_uke_vendor=.*|_uke_vendor=$vendor|" \
    -e "s|/proc/device-tree/compatible|$tmp/compatible|g" \
    -e "s|readlink -f /usr/share/wallpapers/Fedora|readlink -f $tmp/wallpapers/Fedora|" \
    -e "s| = /usr/share/wallpapers/F45 \]| = $tmp/wallpapers/F45 ]|" "$script" >"$tmp/env.sh"
get_image() {
    kreadconfig6 --file kscreenlockerrc --group Greeter --group Wallpaper --group org.kde.image --group General --key Image
}
reset_path() {
    export XDG_CONFIG_DIRS="$admin:$vendor:$tmp/last"
}
reset_path
before=$XDG_CONFIG_DIRS
test "$(get_image)" = "$stock"
source "$tmp/env.sh"
after=$XDG_CONFIG_DIRS
[[ $after == "$admin:$panel/xdg:$vendor:$tmp/last" && $(get_image) == "$chosen" ]]
source "$tmp/env.sh"
[[ $after == "$XDG_CONFIG_DIRS" ]]
for dir in "$admin" "$XDG_CONFIG_HOME"; do
    sed 's|file:///usr/share/wallpapers/Fedora/|file:///my-choice.jpg|g' "$vendor/kscreenlockerrc" >"$dir/kscreenlockerrc"
    test "$(get_image)" = file:///my-choice.jpg
    reset_path
    source "$tmp/env.sh"
    [[ $before == "$XDG_CONFIG_DIRS" && $(get_image) == file:///my-choice.jpg ]]
    rm "$dir/kscreenlockerrc"
done
printf '[Greeter]\nWallpaperPlugin=org.kde.color\n' >"$XDG_CONFIG_HOME/kscreenlockerrc"
source "$tmp/env.sh"
[[ $before == "$XDG_CONFIG_DIRS" ]]
rm "$XDG_CONFIG_HOME/kscreenlockerrc"
printf 'other,board\0qcom,sm7675\0' >"$tmp/compatible"
source "$tmp/env.sh"
[[ $before == "$XDG_CONFIG_DIRS" ]]
printf 'xiaomi,uke\0qcom,sm7675\0' >"$tmp/compatible"
ln -sfn F46 "$tmp/wallpapers/Fedora"
source "$tmp/env.sh"
[[ $before == "$XDG_CONFIG_DIRS" && $(get_image) == "$stock" ]]
export XDG_CONFIG_DIRS=$admin
source "$tmp/env.sh"
[[ $admin == "$XDG_CONFIG_DIRS" ]]
echo "KConfig day/night resources, site and user precedence, theme migration and target checks passed"

test "$(readlink "$panel/desktop/wallpapers/Fedora")" = ../../F45
for p in images images_dark; do
    test "$panel/desktop/wallpapers/Fedora/contents/$p/3200x3200.png" -ef "$panel/F45/contents/$p/3200x3200.png"
done
ln -sfn F45 "$tmp/wallpapers/Fedora"
for dirs in /usr/share /usr/local/share:/usr/share:/opt/site /opt/usr/share:/usr/share /opt/custom /usr/share/vendor; do
    export XDG_DATA_DIRS=$dirs
    source "$tmp/env.sh"
    case ":$dirs:" in
        *:/usr/share:*)
            expected=:${dirs}:
            expected=${expected/":/usr/share:"/":$panel/desktop:/usr/share:"}
            expected=${expected#:}
            expected=${expected%:}
            ;;
        *) expected=$dirs ;;
    esac
    [[ $XDG_DATA_DIRS == "$expected" ]]
    source "$tmp/env.sh"
    [[ $XDG_DATA_DIRS == "$expected" ]]
done
unset XDG_DATA_DIRS
source "$tmp/env.sh"
[[ $XDG_DATA_DIRS == "/usr/local/share:$panel/desktop:/usr/share" ]]
export XDG_DATA_DIRS=/usr/share
printf 'other,board\0qcom,sm7675\0' >"$tmp/compatible"
source "$tmp/env.sh"
[[ $XDG_DATA_DIRS == /usr/share ]]
printf 'xiaomi,uke\0qcom,sm7675\0' >"$tmp/compatible"
ln -sfn F46 "$tmp/wallpapers/Fedora"
source "$tmp/env.sh"
[[ $XDG_DATA_DIRS == /usr/share ]]
echo "Plasma wallpaper fallback, board, version, search path precedence and repeat sourcing passed"

kicker=$root/usr/share/senemos/uke/kickoff
fav="kicker-extra-favoritesrc"
cp "$kicker/fedora-defaults" "$vendor/$fav"
read_favorites() {
    kreadconfig6 --file "$fav" --group General --key Prepend
}
reset_path
stock=$(read_favorites)
[[ $stock == 'preferred://browser;org.kde.kontact.desktop;systemsettings.desktop;org.kde.dolphin.desktop;org.kde.kwrite.desktop;org.kde.konsole.desktop;org.kde.discover.desktop' ]]
expected=${stock//;/;applications:}
source "$tmp/env.sh"
[[ $XDG_CONFIG_DIRS == "$admin:$kicker/xdg:$vendor:$tmp/last" && $(read_favorites) == "$expected" ]]
source "$tmp/env.sh"
[[ $XDG_CONFIG_DIRS == "$admin:$kicker/xdg:$vendor:$tmp/last" ]]
for dir in "$admin" "$XDG_CONFIG_HOME";do
    printf '[General]\nPrepend=site.desktop\n' >"$dir/$fav"
    [[ $(read_favorites) == site.desktop ]]
    rm "$dir/$fav"
done
reset_path
printf 'other,board\0' >"$tmp/compatible"
source "$tmp/env.sh"
[[ $(read_favorites) == "$stock" ]]
printf 'xiaomi,uke\0' >"$tmp/compatible"
printf '[General]\nPrepend=new.desktop\n' >"$vendor/$fav"
source "$tmp/env.sh"
[[ $(read_favorites) == new.desktop ]]
echo "Kickoff application URLs, default order, site and user settings and vendor updates passed"

unset PLASMA_PRELOAD_POLICY
printf 'other,board\0' >"$tmp/compatible"
source "$tmp/env.sh"
[[ ! -v PLASMA_PRELOAD_POLICY ]]
printf 'xiaomi,uke\0qcom,sm7675\0' >"$tmp/compatible"
source "$tmp/env.sh"
source "$tmp/env.sh"
sh -c 'test "$PLASMA_PRELOAD_POLICY" = none'
for policy in aggressive adaptive '' none; do
    export PLASMA_PRELOAD_POLICY=$policy
    source "$tmp/env.sh"
    [[ $PLASMA_PRELOAD_POLICY == "$policy" ]]
done
echo "Plasma widget loading, board and override checks passed"
