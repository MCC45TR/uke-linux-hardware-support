# SPDX-License-Identifier: MIT
# Sourced by startplasma after Fedora's env.sh. Insert one KConfig fallback
# just before the Fedora defaults. Personal and site settings stay first.
_uke_panel=/usr/share/senemos/uke/lockscreen
_uke_vendor=/usr/share/kde-settings/kde-profile/default/xdg
case ":${XDG_CONFIG_DIRS-}:" in
    *:"$_uke_panel/xdg":*) ;;
    *:"$_uke_vendor":*)
        if [ -r /proc/device-tree/compatible ] &&
           grep -zFxq xiaomi,uke /proc/device-tree/compatible &&
           [ -r "$_uke_panel/F45/contents/images/3200x3200.png" ] &&
           [ -r "$_uke_panel/F45/contents/images_dark/3200x3200.png" ] &&
           [ "$(readlink -f /usr/share/wallpapers/Fedora)" = /usr/share/wallpapers/F45 ] &&
           [ "$(kreadconfig6 --file kscreenlockerrc --group Greeter --key WallpaperPlugin)" = org.kde.image ] &&
           [ "$(kreadconfig6 --file kscreenlockerrc --group Greeter --group Wallpaper --group org.kde.image --group General --key Image)" = file:///usr/share/wallpapers/Fedora/ ]; then
            _uke_head=${XDG_CONFIG_DIRS%%"$_uke_vendor"*}
            _uke_tail=${XDG_CONFIG_DIRS#*"$_uke_vendor"}
            XDG_CONFIG_DIRS="$_uke_head$_uke_panel/xdg:$_uke_vendor$_uke_tail"
            export XDG_CONFIG_DIRS
            unset _uke_head _uke_tail
        fi
        ;;
esac

# Plasma resolves a theme's default wallpaper by name. Keep explicit files,
# the user's data directory and earlier site directories ahead of this alias.
_uke_data=${XDG_DATA_DIRS:-/usr/local/share:/usr/share}
case ":$_uke_data:" in
    *:"$_uke_panel/desktop":*) ;;
    *:/usr/share:*)
        if [ -r /proc/device-tree/compatible ] &&
           grep -zFxq xiaomi,uke /proc/device-tree/compatible &&
           [ "$(readlink -f /usr/share/wallpapers/Fedora)" = /usr/share/wallpapers/F45 ] &&
           [ -s "$_uke_panel/desktop/wallpapers/Fedora/contents/images/3200x3200.png" ] &&
           [ -s "$_uke_panel/desktop/wallpapers/Fedora/contents/images_dark/3200x3200.png" ]; then
            _uke_data=:$_uke_data:
            _uke_head=${_uke_data%%:/usr/share:*}
            _uke_tail=${_uke_data#*:/usr/share:}
            _uke_data=$_uke_head:$_uke_panel/desktop:/usr/share:$_uke_tail
            _uke_data=${_uke_data#:}
            XDG_DATA_DIRS=${_uke_data%:}
            export XDG_DATA_DIRS
            unset _uke_head _uke_tail
        fi
        ;;
esac
unset _uke_panel _uke_vendor _uke_data

# Kickoff migrates bare desktop IDs through an empty activities query on a
# new profile. Let it import the same entries as application URLs instead.
# Keep the original search order above Fedora and leave custom lists alone.
_uke_vendor=/usr/share/kde-settings/kde-profile/default/xdg
_uke_kicker=/usr/share/senemos/uke/kickoff
case ":${XDG_CONFIG_DIRS-}:" in
    *:"$_uke_kicker/xdg":*) ;;
    *:"$_uke_vendor":*)
        if [ -r /proc/device-tree/compatible ] &&
           grep -zFxq xiaomi,uke /proc/device-tree/compatible &&
           [ -r "$_uke_kicker/xdg/kicker-extra-favoritesrc" ] &&
           [ -r "$_uke_vendor/kicker-extra-favoritesrc" ] &&
           [ -x /usr/bin/cmp ] &&
           /usr/bin/cmp -s "$_uke_kicker/fedora-defaults" "$_uke_vendor/kicker-extra-favoritesrc"; then
            _uke_head=${XDG_CONFIG_DIRS%%"$_uke_vendor"*}
            _uke_tail=${XDG_CONFIG_DIRS#*"$_uke_vendor"}
            XDG_CONFIG_DIRS="$_uke_head$_uke_kicker/xdg:$_uke_vendor$_uke_tail"
            export XDG_CONFIG_DIRS
            unset _uke_head _uke_tail
        fi
        ;;
esac
unset _uke_vendor _uke_kicker

# Create the full view of each Plasma widget when it first opens. Leave
# explicit preload preferences, including an empty override, untouched.
if [ -z "${PLASMA_PRELOAD_POLICY+x}" ] &&
   [ -r /proc/device-tree/compatible ] &&
   grep -zFxq xiaomi,uke /proc/device-tree/compatible; then
    export PLASMA_PRELOAD_POLICY=none
fi
