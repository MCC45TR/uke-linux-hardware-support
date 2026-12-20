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
unset _uke_panel _uke_vendor
