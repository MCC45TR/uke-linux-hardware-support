#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

scratch=$(mktemp -d)
trap 'find "$scratch" -depth -delete' EXIT
export XDG_CONFIG_HOME=$scratch/config
source "$1"

mode=normal
fake_path=$fragment
fake_wrapper=$wrapper
manager() {
    case "$*" in
        "show --property=FragmentPath --value $unit") printf '%s\n' "$fake_path" ;;
        "show --property=ExecStart --value $unit") printf '{ path=%s ; }\n' "$fake_wrapper" ;;
        "cat $unit")
            if [[ $mode != not_loaded ]]; then printf '# %s\n' "$dropin"; fi
            ;;
        daemon-reload) [[ $mode != offline ]] ;;
        *) printf 'Unexpected systemctl action: %s\n' "$*" >&2; return 99 ;;
    esac
}
supported_version() { [[ $mode != unsupported ]] || error 'Unsupported KWin'; }
service_environment() {
    local first=${settings[0]} last=${settings[-1]}
    local setting=${first%%=*} value=${first#*=}
    case "$mode" in
        overridden) printf 'as 1 "%s=%s"\n' "$setting" "$((1 - value))" ;;
        quoted) printf 'as 1 "OTHER=some %s=%s embedded value"\n' "$setting" "$value" ;;
        direct_disabled)
            printf 'as 3 "KWIN_DRM_NO_DIRECT_SCANOUT=1"'
            printf ' "%s"' "${settings[@]}"
            printf '\n'
            ;;
        missing_last)
            printf 'as %d' "$((${#settings[@]} - 1))"
            printf ' "%s"' "${settings[@]:0:${#settings[@]}-1}"
            printf '\n'
            ;;
        *)
            printf 'as %d "OTHER=value"' "$((${#settings[@]} + 1))"
            printf ' "%s"' "${settings[@]}"
            printf '\n'
            ;;
    esac
    case "$mode" in
        unset) printf 'as 1 "%s"\n' "$setting" ;;
        unset_assignment) printf 'as 1 "%s=%s"\n' "$setting" "$value" ;;
        unset_last) printf 'as 1 "%s"\n' "${last%%=*}" ;;
        *) printf 'as 0\n' ;;
    esac
    if [[ $mode == envfile ]]; then printf 'a(sb) 1 "/etc/kwin-env" false\n'; else printf 'a(sb) 0\n'; fi
    printf 's ""\n'
}

run() ( main "$@" )
refuses() {
    if run "$@" >"$scratch/rejected.out" 2>"$scratch/rejected.err"; then
        printf 'Unexpected success for %s in %s mode\n' "$*" "$mode" >&2
        exit 1
    fi
}
expect() {
    local expected_profile=${4-direct-scanout-off}
    local -a args=("$1")
    if (($# == 4)); then args+=("$4"); fi
    run "${args[@]}" | grep -Fx \
        "{\"schema\":\"org.uke.control.kwin-fallback.v1\",\"profile\":\"$expected_profile\",\"state\":\"$2\",\"effect\":\"$3\"}" >/dev/null
}

expect status unconfigured next_compositor_start
expect restore unconfigured next_compositor_start

mode=unsupported
refuses enable
[[ ! -e $XDG_CONFIG_HOME ]]
mode=normal
fake_wrapper=/usr/bin/unrelated
refuses enable
[[ ! -e $XDG_CONFIG_HOME ]]
fake_wrapper=$wrapper
fake_path=/etc/systemd/user/$unit
refuses enable
[[ ! -e $XDG_CONFIG_HOME ]]
fake_path=$fragment

mkdir -p "${dropin%/*}"
other=${dropin%/*}/70-user.conf
printf '[Service]\nEnvironment=OTHER=value\n' > "$other"
expect enable configured next_compositor_start
expect enable configured next_compositor_start
expect status configured next_compositor_start
cmp "$dropin" <(payload)
expect restore unconfigured next_compositor_start
expect restore unconfigured next_compositor_start
[[ ! -e $dropin ]]
cmp "$other" <(printf '[Service]\nEnvironment=OTHER=value\n')

for mode in overridden quoted unset envfile not_loaded offline; do
    refuses enable
    [[ ! -e $dropin ]]
done

mode=normal
expect enable configured next_compositor_start
mode=offline
expect restore unconfigured next_user_manager_reload
[[ ! -e $dropin ]]
cmp "$other" <(printf '[Service]\nEnvironment=OTHER=value\n')

mode=normal
printf 'Foreign profile file\n' > "$dropin"
refuses enable
refuses restore
cmp "$dropin" <(printf 'Foreign profile file\n')
unlink -- "$dropin"
ln -s -- "$other" "$dropin"
refuses enable
refuses restore
[[ -L $dropin ]]
unlink -- "$dropin"
cmp "$other" <(printf '[Service]\nEnvironment=OTHER=value\n')

cursor_dropin=${dropin%/*}/90-uke-software-cursor.conf
expect status unconfigured next_compositor_start software-cursor
refuses enable unknown
refuses restore ''
expect enable configured next_compositor_start
expect enable configured next_compositor_start software-cursor
expect enable configured next_compositor_start software-cursor
expect status configured next_compositor_start software-cursor
cmp "$dropin" <(payload)
grep -Fx 'Environment=KWIN_FORCE_SW_CURSOR=1' "$cursor_dropin"
expect restore unconfigured next_compositor_start direct-scanout-off
[[ ! -e $dropin && -f $cursor_dropin ]]
expect status configured next_compositor_start software-cursor
expect restore unconfigured next_compositor_start software-cursor
[[ ! -e $cursor_dropin ]]
mode=overridden
refuses enable software-cursor
[[ ! -e $cursor_dropin ]]
mode=normal
expect enable configured next_compositor_start
ln -s -- "$other" "$cursor_dropin"
refuses restore software-cursor
[[ -L $cursor_dropin ]]
cmp "$dropin" <(payload)
unlink -- "$cursor_dropin"
expect restore unconfigured next_compositor_start
cmp "$other" <(printf '[Service]\nEnvironment=OTHER=value\n')

buffer_dropin=${dropin%/*}/90-uke-buffer-age-off.conf
expect status unconfigured next_compositor_start buffer-age-off
expect enable configured next_compositor_start software-cursor
expect enable configured next_compositor_start buffer-age-off
expect enable configured next_compositor_start buffer-age-off
grep -Fx 'Environment=KWIN_USE_BUFFER_AGE=0' "$buffer_dropin"
expect status configured next_compositor_start buffer-age-off
expect restore unconfigured next_compositor_start buffer-age-off
[[ ! -e $buffer_dropin && -f $cursor_dropin ]]
expect restore unconfigured next_compositor_start software-cursor
for mode in overridden quoted unset unset_assignment; do
    refuses enable buffer-age-off
    [[ ! -e $buffer_dropin ]]
done
mode=normal

compat_dropin=${dropin%/*}/90-uke-compatibility.conf
expect status unconfigured next_compositor_start compatibility
expect enable configured next_compositor_start software-cursor
expect enable configured next_compositor_start compatibility
expect enable configured next_compositor_start compatibility
expect status configured next_compositor_start compatibility
cmp "$compat_dropin" <(printf '%s\n' '# Uke Control diagnostic profile: compatibility/v1' '[Service]' \
    'Environment=KWIN_DRM_NO_DIRECT_SCANOUT=1' 'Environment=KWIN_FORCE_SW_CURSOR=1' 'Environment=KWIN_USE_BUFFER_AGE=0')
expect restore unconfigured next_compositor_start compatibility
[[ ! -e $compat_dropin && -f $cursor_dropin ]]
for mode in missing_last unset_last offline; do
    refuses enable compatibility
    [[ ! -e $compat_dropin && -f $cursor_dropin ]]
done
mode=normal
expect restore unconfigured next_compositor_start software-cursor
ln -s -- "$other" "$compat_dropin"
refuses enable compatibility
refuses restore compatibility
[[ -L $compat_dropin ]]
unlink -- "$compat_dropin"

color_dropin=${dropin%/*}/90-uke-plane-color-off.conf
printf '[Service]\nEnvironment=KWIN_DRM_USE_COLOR_PIPELINE=1 OTHER=value\n' > "$other"
expect status unconfigured next_compositor_start plane-color-off
expect enable configured next_compositor_start plane-color-off
expect enable configured next_compositor_start compatibility
cmp "$color_dropin" <(printf '%s\n' '# Uke Control diagnostic profile: plane-color-off/v1' '[Service]' \
    'Environment=KWIN_DRM_USE_COLOR_PIPELINE=0')
expect restore unconfigured next_compositor_start plane-color-off
[[ ! -e $color_dropin && -f $compat_dropin ]]
cmp "$other" <(printf '[Service]\nEnvironment=KWIN_DRM_USE_COLOR_PIPELINE=1 OTHER=value\n')
expect restore unconfigured next_compositor_start compatibility
for mode in overridden unset_assignment envfile; do
    refuses enable plane-color-off
    [[ ! -e $color_dropin ]]
done
mode=normal

mode=normal
video_dropin=${dropin%/*}/90-uke-video-scanout.conf
expect status unconfigured next_compositor_start video-scanout
expect enable configured next_compositor_start video-scanout
grep -Fx 'Environment=KWIN_DRM_USE_COLOR_PIPELINE=1' "$video_dropin"
grep -Fx 'Environment=KWIN_USE_OVERLAYS=1' "$video_dropin"
expect status configured next_compositor_start video-scanout
expect restore unconfigured next_compositor_start video-scanout
[[ ! -e $video_dropin ]]
mode=direct_disabled
refuses enable video-scanout
[[ ! -e $video_dropin ]]
mode=normal

overlay_dropin=${dropin%/*}/90-uke-overlays-off.conf
expect status unconfigured next_compositor_start overlays-off
expect enable configured next_compositor_start software-cursor
expect enable configured next_compositor_start overlays-off
expect enable configured next_compositor_start overlays-off
cmp "$overlay_dropin" <(printf '%s\n' '# Uke Control diagnostic profile: overlays-off/v1' '[Service]' \
    'Environment=KWIN_USE_OVERLAYS=0')
refuses enable video-scanout
grep -Fx 'Restore the conflicting KWin overlay profile first.' "$scratch/rejected.err"
[[ ! -e $video_dropin && -f $overlay_dropin && -f $cursor_dropin ]]
expect restore unconfigured next_compositor_start overlays-off
[[ ! -e $overlay_dropin && -f $cursor_dropin ]]
expect restore unconfigured next_compositor_start software-cursor
expect enable configured next_compositor_start video-scanout
refuses enable overlays-off
grep -Fx 'Restore the conflicting KWin overlay profile first.' "$scratch/rejected.err"
[[ -f $video_dropin && ! -e $overlay_dropin ]]
expect restore unconfigured next_compositor_start video-scanout
for mode in overridden unset_assignment envfile offline; do
    refuses enable overlays-off
    [[ ! -e $overlay_dropin ]]
done
mode=normal
ln -s -- "$other" "$overlay_dropin"
refuses restore overlays-off
[[ -L $overlay_dropin ]]
unlink -- "$overlay_dropin"

exec 8<"${dropin%/*}"
flock -n 8
refuses enable
[[ ! -e $dropin ]]
[[ $(find "${dropin%/*}" -maxdepth 1 -type f -printf '%f\n') == 70-user.conf ]]
printf '%s\n' 'KWin independent fallback lifecycle, conflict handling and restoration passed.'
