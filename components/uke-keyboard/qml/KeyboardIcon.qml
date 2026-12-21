import QtQuick
import QtQuick.Controls.impl as ControlImpl

// Qt resolves the theme name first and uses the bundled artwork for gaps.
ControlImpl.IconImage {
    required property url fallback
    objectName: "keyboard-symbol"
    source: fallback
    sourceSize: Qt.size(width, height)
    // Qt may shorten keyboard-tab and keyboard-shift to the same keyboard
    // icon. Require the actual action before replacing the key artwork.
    readonly property var provider: Window.window?.nativeBridge ?? Window.window?.nativePanel
    name: {
        if (!themeName || !provider?.hasThemeIcon)
            return ""
        const symbolic = themeName + "-symbolic"
        if (provider.hasThemeIcon(symbolic))
            return symbolic
        return provider.hasThemeIcon(themeName) ? themeName : ""
    }
    readonly property string themeName: {
        const file = fallback.toString().split("/").pop()
        switch (file) {
        case "keyboard-hide.svg": return "input-keyboard-virtual-hide"
        case "tab.svg": return "keyboard-tab"
        case "enter.svg": return "keyboard-enter"
        case "backspace.svg": return "edit-clear-locationbar-ltr"
        case "shift.svg": return "keyboard-shift"
        case "caps-lock.svg": return "keyboard-caps-locked"
        case "globe.svg": return "globe"
        case "private-typing.svg": return "object-locked"
        case "clipboard.svg": return "edit-paste"
        case "emoji.svg": return "smiley"
        case "super.svg": return "start-here-kde"
        case "menu.svg": return "application-menu"
        case "volume-up.svg": return "audio-volume-high"
        case "volume-down.svg": return "audio-volume-low"
        case "volume-mute.svg": return "audio-volume-muted"
        case "mic-mute.svg": return "microphone-sensitivity-muted"
        case "brightness-up.svg": return "brightness-high"
        case "brightness-down.svg": return "brightness-low"
        case "previous.svg": return "media-skip-backward"
        case "next.svg": return "media-skip-forward"
        case "play-pause.svg": return "media-playback-start"
        case "stop.svg": return "media-playback-stop"
        case "capture.svg": return "spectacle"
        case "calculator.svg": return "accessories-calculator"
        case "copy.svg": return "edit-copy"
        case "paste.svg": return "edit-paste"
        case "mouse-left.svg": return "input-mouse-click-left"
        case "mouse-middle.svg": return "input-mouse-click-middle"
        case "mouse-right.svg": return "input-mouse-click-right"
        default: return file.replace(/\.svg$/, "")
        }
    }
}
