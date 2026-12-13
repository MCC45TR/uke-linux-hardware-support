#!/usr/bin/env bash
set -euo pipefail

probe=$(realpath -- "$1")
test -x "$probe"
fixture=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
pointer=
outputs=1
mode=${3:-}
if [[ $# -ge 2 ]]; then
    pointer=$(realpath -- "$2")
    test -x "$pointer"
    export UKE_KWIN_PANEL_QML="$fixture/PanelProbe.qml"
fi
case "$mode" in
    second-output) outputs=2 ;;
    virtual-keyboard | turkish-f | turkish-f-picker | turkish-f-uppercase | layout-sync | automatic-touch | automatic-first-touch | automatic-first-mouse | automatic-mouse | automatic-late-mouse | automatic-mirror-mouse)
        test -n "$pointer"
        export UKE_KWIN_PANEL_QML="$fixture/VirtualKeyboardProbe.qml"
        export UKE_TEST_VIRTUAL_KEYBOARD=1
        case "$mode" in
            turkish-f) export UKE_KWIN_PANEL_QML="$fixture/TurkishFProbe.qml" ;;
            turkish-f-picker) export UKE_KWIN_PANEL_QML="$fixture/TurkishFPickerProbe.qml" ;;
            turkish-f-uppercase) export UKE_KWIN_PANEL_QML="$fixture/TurkishFUppercaseProbe.qml" ;;
            layout-sync) export UKE_KWIN_PANEL_QML="$fixture/PlasmaLayoutProbe.qml" ;;
            automatic-mirror-mouse)
                outputs=2
                export UKE_KWIN_PANEL_QML="$fixture/MirrorPanelProbe.qml"
                ;;
        esac
        ;;
    reopen | "") ;;
    *) exit 2 ;;
esac
scratch=$(mktemp -d)
trap 'find "$scratch" -depth -delete' EXIT
install -d -m 700 "$scratch"/{config,data,cache,runtime}

export XDG_CONFIG_HOME="$scratch/config"
export XDG_DATA_HOME="$scratch/data"
export XDG_CACHE_HOME="$scratch/cache"
export XDG_RUNTIME_DIR="$scratch/runtime"
case "$mode" in
    automatic-touch | automatic-mirror-mouse)
        printf '[Wayland]\nVirtualKeyboardMode=1\n' >"$XDG_CONFIG_HOME/kwinrc"
        ;;
    automatic-first-touch | automatic-first-mouse | automatic-mouse | automatic-late-mouse)
        printf '[Wayland]\nVirtualKeyboardMode=2\n' >"$XDG_CONFIG_HOME/kwinrc"
        ;;
    layout-sync)
        printf '[Layout]\nUse=true\nLayoutList=tr,tr,us\nVariantList=,f,\nDisplayNames=One,Two,Three\n' >"$XDG_CONFIG_HOME/kxkbrc"
        ;;
esac
if [[ $mode == automatic-late-mouse ]]; then
    export UKE_KWIN_LATE_PROVIDER=1
fi
export WAYLAND_DISPLAY=uke-input-probe
if [[ -n $pointer ]]; then
    # The archived synthetic-click fixture accepts only this socket name.
    export WAYLAND_DISPLAY=uke-setup-proof
fi
unset DISPLAY WAYLAND_SOCKET QT_IM_MODULE QT_QPA_PLATFORM XDG_SEAT
if [[ ${UKE_KWIN_PROBE_TRACE:-} == 1 ]]; then
    export WAYLAND_DEBUG=1
elif [[ ${UKE_TEST_VIRTUAL_KEYBOARD:-} == 1 ]]; then
    # Observe the server's receipt of the panel registration.
    export WAYLAND_DEBUG=server
fi

dbus-run-session -- bash -s -- "$scratch" "$probe" "$fixture" "$pointer" "$outputs" "$mode" <<'SESSION'
set -euo pipefail
scratch=$1
probe=$2
fixture=$3
pointer=$4
outputs=$5
mode=$6
export UKE_KWIN_TEST_PROBE="$probe"
provider_log="$scratch/cache/input-method.log"
cat >"$scratch/input-method" <<'PROVIDER'
#!/usr/bin/env bash
export QT_QUICK_BACKEND=software QT_FORCE_STDERR_LOGGING=1
if [[ ${UKE_KWIN_LATE_PROVIDER:-} == 1 ]]; then
    for attempt in {1..50}; do
        show_requests=$(grep -Ec 'zwp_text_input_v2#[0-9]+\.show_input_panel\(' "$XDG_CACHE_HOME/../kwin.log" || true)
        if (( show_requests >= 2 )); then
            break
        fi
        sleep 0.1
    done
    if (( show_requests < 2 )); then
        printf 'The test editor did not ask KWin for the panel before provider startup.\n' >&2
        exit 1
    fi
fi
exec "$UKE_KWIN_TEST_PROBE" >"$XDG_CACHE_HOME/input-method.log" 2>&1
PROVIDER
chmod u+x "$scratch/input-method"
kwin_wayland --virtual --width 800 --height 640 --output-count "$outputs" --socket "$WAYLAND_DISPLAY" \
    --no-lockscreen --no-global-shortcuts --no-kactivities --inputmethod "$scratch/input-method" \
    >"$scratch/kwin.log" 2>&1 &
compositor=$!
client=
cleanup() {
    if [[ -n $client ]]; then
        kill "$client" 2>/dev/null || true
        wait "$client" 2>/dev/null || true
    fi
    kill "$compositor" 2>/dev/null || true
    wait "$compositor" 2>/dev/null || true
}
trap cleanup EXIT

for attempt in {1..40}; do
    if [[ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]]; then
        break
    fi
    kill -0 "$compositor"
    sleep 0.1
done
test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"

if [[ $mode == automatic-mirror-mouse ]]; then
    env -u WAYLAND_DEBUG QT_QPA_PLATFORM=wayland QT_NO_XDG_DESKTOP_PORTAL=1 \
        timeout 5s kscreen-doctor output.Virtual-1.mirror.Virtual-0
fi

commit_fixture=CommitProbe.qml
client_timeout=10s
client_trace=${WAYLAND_DEBUG:-}
if [[ $mode == reopen ]]; then
    commit_fixture=ReopenCommitProbe.qml
    client_trace=1
fi
if [[ $mode == automatic-* ]]; then
    commit_fixture=AutomaticCommitProbe.qml
    client_trace=1
elif [[ $mode == turkish-f-uppercase ]]; then
    commit_fixture=DottedICommitProbe.qml
    client_trace=1
elif [[ $mode == virtual-keyboard || $mode == turkish-f* || $mode == layout-sync ]]; then
    commit_fixture=BackspaceCommitProbe.qml
    client_trace=1
fi
if [[ $mode == layout-sync || $mode == automatic-mirror-mouse ]]; then
    client_timeout=22s
fi
panel_x=400
expected_output=Virtual-0
if (( outputs == 2 )) && [[ $mode != automatic-mirror-mouse ]]; then
    panel_x=1200
    expected_output=Virtual-1
fi
QT_QUICK_BACKEND=software QT_QPA_PLATFORM=wayland WAYLAND_DEBUG="$client_trace" \
    timeout --kill-after=2s "$client_timeout" /usr/lib64/qt6/bin/qml "$fixture/$commit_fixture" \
    >"$scratch/client.log" 2>&1 &
client=$!

wait_for_visibility() {
    for attempt in {1..30}; do
        if [[ $("${keyboard[@]}" org.kde.kwin.VirtualKeyboard.visible) == "$1" ]]; then
            return 0
        fi
        sleep 0.1
    done
    printf 'Timed out waiting for KWin virtual keyboard visibility=%s.\n' "$1" >&2
    grep -E 'zwp_text_input_v[23]#[0-9]+\.(enable|show_input_panel|update_state)|wl_touch#[0-9]+\.(down|up)|wl_pointer#[0-9]+\.button|pos.*config' "$scratch/client.log" | tail -14 >&2 || true
    if [[ ${UKE_KWIN_PROBE_TRACE:-} == 1 ]]; then
        grep -E 'get_input_panel_surface|set_toplevel\(wl_output|activate\(new id zwp_input_method|forceActivate|[Ee]rror|[Ww]arning|qml:' "$scratch/kwin.log" | tail -22 >&2 || true
        if [[ -f $provider_log ]]; then
            grep -E 'qt\.virtualkeyboard|[Ee]rror|[Ww]arning|failed|qml:|^file://' "$provider_log" | tail -22 >&2 || true
        fi
    fi
    [[ ! -f $provider_log ]] || tail -n 15 "$provider_log" >&2
    tail -n 15 "$scratch/kwin.log" >&2
    return 1
}

wait_for_first_text() {
    # The pointer client roundtrip does not acknowledge text delivery.
    local marker='set_title("uke-panel-first-key-received")'
    for attempt in {1..30}; do
        grep -Fq "$marker" "$scratch/client.log" && return 0
        sleep 0.1
    done
    printf 'Qt did not acknowledge receipt of the first key.\n' >&2
    if [[ ${UKE_KWIN_PROBE_TRACE:-} == 1 ]]; then
        grep -E 'UKE_VK_|qt\.virtualkeyboard|wl_pointer#[0-9]+\.(enter|button)|commit_string|preedit_string|keysym' "$provider_log" | tail -40 >&2 || true
        grep -E 'set_title|text_input_v[23]#[0-9]+\.(commit_string|preedit_string|done)' "$scratch/client.log" | tail -12 >&2 || true
    fi
    tail -n 12 "$scratch/kwin.log" >&2
    return 1
}

wait_for_record() {
    local file=$1 pattern=$2
    for attempt in {1..30}; do
        grep -Eq "$pattern" "$file" && return 0
        sleep 0.1
    done
    printf 'Missing record %s in %s.\n' "$pattern" "${file##*/}" >&2
    tail -n 15 "$file" >&2
    return 1
}

click() {
    if [[ $mode == automatic-* ]]; then
        env -u WAYLAND_DEBUG UKE_KWIN_ISOLATED_INPUT=1 "$pointer" "${mode##*-}" "$@"
    else
        env -u WAYLAND_DEBUG "$pointer" "$@"
    fi
}

if [[ -n $pointer ]]; then
    keyboard=(qdbus-qt6 org.kde.KWin /VirtualKeyboard)
    if [[ $mode != automatic-* ]]; then
        for attempt in {1..35}; do
            if [[ $("${keyboard[@]}" org.kde.kwin.VirtualKeyboard.active 2>/dev/null) == true ]]; then
                break
            fi
            sleep 0.1
        done
    fi
    if [[ ${UKE_TEST_VIRTUAL_KEYBOARD:-} == 1 && $mode != automatic-late-mouse ]]; then
        wait_for_record "$scratch/kwin.log" 'zwp_input_panel_v1#[0-9]+\.get_input_panel_surface\('
    fi
    if (( outputs == 2 )) && [[ $mode != automatic-mirror-mouse ]]; then
        # Change the active output while the first output's text field holds focus.
        env -u WAYLAND_DEBUG "$pointer" "$((panel_x + 1))" 320
    fi
    if [[ $mode == automatic-* ]]; then
        wait_for_record "$scratch/client.log" 'wl_keyboard#[0-9]+\.enter\('
    fi
    output=$(qdbus-qt6 org.kde.KWin /KWin org.kde.KWin.activeOutputName)
    printf 'KWin active output before opening the panel is %s.\n' "$output"
    if [[ $output != "$expected_output" ]]; then
        printf 'Expected the active output to be %s.\n' "$expected_output" >&2
        exit 1
    fi
    if [[ $mode == automatic-* ]]; then
        wait_for_visibility false
        if [[ $mode == automatic-touch ]]; then
            env -u WAYLAND_DEBUG UKE_KWIN_ISOLATED_INPUT=1 "$pointer" mouse 400 320
            wait_for_record "$scratch/client.log" 'zwp_text_input_v[23]#[0-9]+\.enable\('
            for attempt in {1..6}; do
                if [[ $("${keyboard[@]}" org.kde.kwin.VirtualKeyboard.visible) != false ]]; then
                    printf 'Mouse opened the panel in non-mouse input mode.\n' >&2
                    exit 1
                fi
                sleep 0.1
            done
            printf 'Mouse focused the editor and the panel remained hidden.\n'
        fi
        click 400 320
        printf 'The test focused the editor using %s input.\n' "${mode##*-}"
        if [[ $mode == automatic-late-mouse ]]; then
            wait_for_record "$scratch/client.log" 'zwp_text_input_v2#[0-9]+\.enable\('
            if [[ $("${keyboard[@]}" org.kde.kwin.VirtualKeyboard.visible) == false ]]; then
                # Create the existing editor and pending show before starting the provider.
                click 400 320
                printf 'The test requested the panel again on the enabled editor.\n'
            fi
        fi
    else
        "${keyboard[@]}" org.kde.kwin.VirtualKeyboard.forceActivate
    fi
    wait_for_visibility true
    if [[ $mode == automatic-mirror-mouse ]]; then
        test "$("${keyboard[@]}" org.kde.kwin.VirtualKeyboard.mode)" = 1
        wait_for_record "$provider_log" 'UKE_MIRROR_PAD [0-9]+ [0-9]+'
        read -r pad_x pad_y <<<"$(awk '/UKE_MIRROR_PAD [0-9]+ [0-9]+/ {print $(NF-1), $NF; exit}' "$provider_log")"
        env -u WAYLAND_DEBUG UKE_KWIN_ISOLATED_INPUT=1 "$pointer" touch-drag "$pad_x" "$pad_y" "$((pad_x + 34))" "$pad_y"
        wait_for_record "$scratch/kwin.log" 'org_kde_kwin_fake_input#[0-9]+\.pointer_motion\([1-9]'
        printf 'The mirror touchpad moved the pointer while KWin retained touch-only mode.\n'
    fi
    if [[ $mode == layout-sync ]]; then
        layouts=(busctl --address="$DBUS_SESSION_BUS_ADDRESS" call org.kde.keyboard /Layouts org.kde.KeyboardLayouts)
        wait_for_locale() {
            for attempt in {1..30}; do
                [[ $(awk '/UKE_PLASMA_LOCALE / {locale=$NF} END {print locale}' "$provider_log") == "$1" ]] && return 0
                sleep .1
            done
            tail -n 12 "$provider_log" >&2
            return 1
        }
        wait_for_locale tr_TR
        wait_for_record "$provider_log" 'UKE_VK_GLOBE [0-9]+ [0-9]+'
        test "$("${layouts[@]}" setLayout u 1)" = 'b true'
        wait_for_locale tr_TR@f
        test "$("${layouts[@]}" setLayout u 2)" = 'b true'
        wait_for_locale en_US
        test "$("${layouts[@]}" setLayout u 0)" = 'b true'
        wait_for_locale tr_TR
        click 136 608
        click 152 557
        for attempt in {1..30}; do
            [[ $("${layouts[@]}" getLayout) == 'u 1' ]] && break
            sleep .1
        done
        test "$("${layouts[@]}" getLayout)" = 'u 1'
        printf 'Plasma selected Q, F and English. The rendered Turkish F menu moved Plasma to the F group.\n'

        kwriteconfig6 --file kxkbrc --group Layout --key VariantList --notify 'f,,dvorak'
        for attempt in {1..30}; do
            "${layouts[@]}" getLayoutsList | grep -qi Dvorak && break
            sleep .1
        done
        "${layouts[@]}" getLayoutsList | grep -qi Dvorak
        test "$("${layouts[@]}" setLayout u 1)" = 'b true'
        wait_for_locale tr_TR
        test "$("${layouts[@]}" setLayout u 2)" = 'b true'
        sleep .2
        wait_for_locale tr_TR
        test "$("${layouts[@]}" setLayout u 0)" = 'b true'
        wait_for_locale tr_TR@f
        printf 'The provider followed reordering and retained its locale on an unsupported Dvorak layout.\n'
    fi
    case "$mode" in
        turkish-f-picker) markers=(UKE_VK_GLOBE UKE_VK_PICK_F) ;;
        turkish-f-uppercase) markers=(UKE_VK_SHIFT) ;;
        *) markers=() ;;
    esac
    if (( ${#markers[@]} )); then
        for marker in "${markers[@]}"; do
            wait_for_record "$provider_log" "$marker [0-9]+ [0-9]+"
            read -r pick_x pick_y <<<"$(awk -v marker="$marker" '$2 == marker {print $3, $4; exit}' "$provider_log")"
            [[ $pick_x =~ ^[0-9]+$ && $pick_y =~ ^[0-9]+$ ]]
            (( pick_x < 800 && pick_y < 640 ))
            click "$pick_x" "$pick_y"
            printf 'The test clicked %s at (%d, %d).\n' "$marker" "$pick_x" "$pick_y"
        done
    fi
    panel_y=600
    if [[ ${UKE_TEST_VIRTUAL_KEYBOARD:-} == 1 ]]; then
        keys=
        for attempt in {1..30}; do
            keys=$(awk '/UKE_VK_KEYS [0-9]+ [0-9]+ [0-9]+ [0-9]+/ {print $(NF-3), $(NF-2), $(NF-1), $NF; exit}' "$provider_log")
            [[ -z $keys ]] || break
            sleep 0.1
        done
        if [[ ! $keys =~ ^[0-9]+\ [0-9]+\ [0-9]+\ [0-9]+$ ]]; then
            printf 'Qt Virtual Keyboard did not expose the Turkish letter and Backspace keys.\n' >&2
            grep -E 'qt\.virtualkeyboard|[Ee]rror|[Ww]arning|failed|qml:|^file://|zwp_input_method_context_v1#[0-9]+\.(content_type|commit_state)' "$provider_log" | head -30 >&2 || true
            tail -n 16 "$provider_log" >&2
            exit 1
        fi
        read -r panel_x panel_y erase_x erase_y <<< "$keys"
        if (( panel_x >= 800 || erase_x >= 800 || panel_y >= 640 || erase_y >= 640 )); then
            printf 'A reported key lies outside the virtual display (%s).\n' "$keys" >&2
            exit 1
        fi
        if [[ $mode == turkish-f* || $mode == layout-sync ]] && (( panel_x >= 250 )); then
            printf 'Turkish F should place ğ near the left edge, got x=%d.\n' "$panel_x" >&2
            exit 1
        fi
    fi
    if ! click "$panel_x" "$panel_y"; then
        printf 'The isolated pointer fixture could not click the panel.\n' >&2
        exit 1
    fi
    printf 'KWin mapped the input panel and the test clicked a key at (%d, %d).\n' "$panel_x" "$panel_y"
    if [[ ${UKE_TEST_VIRTUAL_KEYBOARD:-} == 1 ]]; then
        wait_for_first_text
        click "$erase_x" "$erase_y"
        printf 'The test clicked Qt Virtual Keyboard Backspace at (%d, %d).\n' "$erase_x" "$erase_y"
    fi
    if [[ $mode == automatic-mirror-mouse ]]; then
        env -u WAYLAND_DEBUG QT_QPA_PLATFORM=wayland QT_NO_XDG_DESKTOP_PORTAL=1 \
            timeout 5s kscreen-doctor output.Virtual-1.mirror.none
        wait_for_record "$scratch/kwin.log" 'org_kde_kwin_fake_input#[0-9]+\.destroy\('
    fi
    if [[ $mode == reopen ]]; then
        wait_for_first_text
        busctl --address="$DBUS_SESSION_BUS_ADDRESS" set-property \
            org.kde.KWin /VirtualKeyboard org.kde.kwin.VirtualKeyboard active b false
        wait_for_visibility false
        "${keyboard[@]}" org.kde.kwin.VirtualKeyboard.forceActivate
        wait_for_visibility true
        env -u WAYLAND_DEBUG "$pointer" "$panel_x" 600
        printf 'KWin hid and reopened the panel, and the test clicked the key again.\n'
    fi
fi

status=0
wait "$client" || status=$?
client=
if (( status != 42 )); then
    printf 'Qt focus probe exited with %s, expected 42\n' "$status" >&2
    if [[ ${UKE_KWIN_PROBE_TRACE:-} == 1 ]]; then
        grep -E 'get_input_panel_surface|set_toplevel\(wl_output|set_fullscreen|wl_pointer#[0-9]+\.(enter|button)|activate\(new id zwp_input_method' "$scratch/kwin.log" | tail -32 >&2 || true
        grep -E 'wl_surface#[0-9]+\.enter|wl_output#[0-9]+\.name|set_fullscreen|text_input_v[23]#[0-9]+\.(enter|leave)' "$scratch/client.log" | tail -18 >&2 || true
    fi
    tail -n 12 "$scratch/kwin.log" >&2
    [[ ! -f $provider_log ]] || tail -n 12 "$provider_log" >&2
    tail -n 12 "$scratch/client.log" >&2
    exit 1
fi

if [[ -z $pointer ]]; then
    grep -F UKE_KWIN_WIRE_COMMIT_SENT "$provider_log"
fi
printf 'Qt text field received the expected input while retaining focus.\n'
SESSION
