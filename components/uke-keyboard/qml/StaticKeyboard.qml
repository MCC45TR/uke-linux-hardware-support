pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

Window {
    id: tablet
    property bool privateTyping: false

    property bool clipboardAvailable: false
    signal shareRequested(int percent)
    signal clipboardRequested()
    property bool leased: false
    readonly property alias leaseRoot: frame
    required property var tabletScreen
    required property var nativePanel
    required property list<string> keycaps
    property bool blurEnabled: false
    property real blurOpacity: 0.70
    readonly property bool padOnly: !!preferences?.typingKeyboard
    readonly property bool compactPad: !padOnly && !!preferences?.physicalMouse && !!preferences?.shrinkWithMouse
    required property bool touchLayout
    required property real keyboardFraction
    readonly property alias actionDeck: deck
    readonly property alias keyboardHost: deck.keyboardHost
    property string wallpaperUrl: ""
    readonly property bool backgroundBlurActive: leased && blurEnabled && wallpaper.status === Image.Ready
    readonly property int themeMode: preferences?.staticTheme ?? 0
    readonly property bool dark: themeMode === 2 || (themeMode === 0 && palette.window.hslLightness < 0.5)
    readonly property bool protection: leased && (preferences?.staticProtection ?? true)
    readonly property bool mediaEnabled: leased && !privateTyping && !!preferences?.showMedia
        && (preferences.mediaTitle || preferences.mediaButtons || preferences.mediaSeek)
    Palette {
        id: custom
        window: tablet.dark ? "#202327" : "#e6e9ed"
        windowText: tablet.dark ? "#f5f6f7" : "#20252b"
        button: tablet.dark ? "#32373e" : "#ffffff"
        buttonText: windowText
        text: windowText
        base: tablet.dark ? "#15181c" : "#ffffff"
        alternateBase: window
        highlight: tablet.palette.highlight
        highlightedText: tablet.palette.highlightedText
        placeholderText: Qt.alpha(windowText, 0.6)
    }
    readonly property var deckPalette: themeMode === 0 ? palette : custom
    onDarkChanged: wallpaperTimer.restart()
    onBlurEnabledChanged: wallpaperTimer.restart()
    Timer {
        id: wallpaperTimer
        interval: 160
        onTriggered: {
            if (tablet.leased && tablet.blurEnabled)
                tablet.nativePanel.refreshWallpaper(tablet.dark)
            else
                tablet.wallpaperUrl = ""
        }
    }
    Connections {
        target: tablet.nativePanel
        ignoreUnknownSignals: true
        function onWallpaperChanged() { if (tablet.blurEnabled) wallpaperTimer.restart() }
        function onWallpaperReady(url) { if (tablet.blurEnabled) tablet.wallpaperUrl = url }
    }
    signal normalRequested()
    signal layoutRequested()
    signal optionsRequested(Item key)
    signal settingsRequested()
    property real letterScale: 1
    property var preferences: null


    // Snapshot the logical size before KWin withdraws DSI from the desktop.
    // The remaining screen may have a different scale and orientation.
    property size leaseSize: Qt.size(0, 0)
    width: leased ? leaseSize.width : tabletScreen ? tabletScreen.width : 1
    height: leased ? leaseSize.height : tabletScreen ? tabletScreen.height : 1
    visible: false
    title: qsTr("PC keyboard and touchpad")
    transientParent: null
    flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowDoesNotAcceptFocus
    color: frame.palette.window

    // Only the offscreen KMS renderer may display the deck.
    Component.onCompleted: {
        if (!leased) {
            nativePanel.normalKeyboard()
            return
        }
        const screen = Qt.application.screens.find(s => s?.name === "DSI-1")
        if (!screen || !screen.width || !screen.height) {
            nativePanel.normalKeyboard()
            return
        }
        leaseSize = Qt.size(screen.width, screen.height)
        nativePanel.startPanelLease(frame)
        nativePanel.setPanelRefresh(preferences.staticRefresh)
        if (blurEnabled) wallpaperTimer.restart()
    }
    Controls.Control {
        id: frame
        palette.window: tablet.deckPalette.window
        palette.windowText: tablet.deckPalette.windowText
        palette.button: tablet.deckPalette.button
        palette.buttonText: tablet.deckPalette.buttonText
        palette.text: tablet.deckPalette.text
        palette.base: tablet.deckPalette.base
        palette.alternateBase: tablet.deckPalette.alternateBase
        palette.highlight: tablet.deckPalette.highlight
        palette.highlightedText: tablet.deckPalette.highlightedText
        palette.placeholderText: tablet.deckPalette.placeholderText
        readonly property size panelSize: tablet.leaseSize
        readonly property bool panelReady: width === panelSize.width && height === panelSize.height
            && deck.width === width && deck.height > height * 0.5
        function paintPanel() { if (tablet.leased) tablet.nativePanel.paintPanelLease() }
        background: Rectangle {
            color: frame.palette.window
            Image {
                id: wallpaper
                anchors.fill: parent
                source: tablet.blurEnabled ? tablet.wallpaperUrl : ""
                smooth: true
                fillMode: Image.PreserveAspectCrop
                opacity: 1 - tablet.blurOpacity
                clip: true
                cache: false
            }
        }
        anchors.fill: parent
        padding: 0
        focusPolicy: Qt.NoFocus

        // Observe contacts with a passive grab so a wake-up touch still
        // reaches the key or touchpad. No backlight or desktop changes.
        PointHandler {
            id: contact
            enabled: tablet.protection
            acceptedDevices: PointerDevice.TouchScreen | PointerDevice.Stylus | PointerDevice.Mouse
            onActiveChanged: if (active) saver.wake()
        }
        Timer {
            id: idle
            objectName: "panel-idle"
            running: tablet.protection && !saver.sleeping && !contact.active && !saver.dimmed
            interval: 120000
            onTriggered: saver.dimmed = true
        }
        Rectangle {
            id: saver
            objectName: "panel-shade"
            anchors.fill: parent
            z: 10000
            color: "black"
            property bool dimmed: false
            property int phase: 0
            property bool sleeping: false
            function wake() {
                dimmed = false
                phase = 0
                if (idle.running)
                    idle.restart()
            }
            Connections {
                target: tablet.nativePanel
                function onPanelActivity() { saver.wake() }
                function onPanelSleepingChanged(asleep) {
                    saver.sleeping = asleep
                    saver.wake()
                }
            }
            opacity: sleeping ? 1 : dimmed ? fade : 0
            property real fade: 0
            onDimmedChanged: if (dimmed) shadeIn.restart()
            NumberAnimation { id: shadeIn; target: saver; property: "fade"; from: 0; to: 0.74; duration: 420 }
            visible: opacity > 0
            Timer {
                running: saver.dimmed
                interval: 60000
                repeat: true
                onTriggered: saver.phase = (saver.phase + 1) % 8
            }
            Connections {
                target: tablet
                function onProtectionChanged() { saver.dimmed = false; saver.phase = 0 }
            }
        }
        contentItem: ColumnLayout {
            spacing: 4
            transform: Translate {
                x: [0,1,2,1,0,-1,-2,-1][saver.phase]
                y: [0,-1,0,1,2,1,0,-1][saver.phase]
            }

            RowLayout {
                Layout.fillWidth: true

                Controls.ToolButton {
                    objectName: "leave-static-keyboard"
                    text: qsTr("Normal keyboard")
                    icon.name: "input-keyboard-virtual"
                    icon.source: "icons/keyboard-dock.svg"
                    focusPolicy: Qt.NoFocus
                    onClicked: tablet.normalRequested()
                    onPressAndHold: tablet.optionsRequested(this)
                }

                Item { Layout.fillWidth: true; Layout.preferredWidth: 1 }
                Loader {
                    id: media
                    objectName: "tablet-media"
                    active: tablet.mediaEnabled
                    source: active ? "MediaStrip.qml" : ""
                    visible: !!item?.player
                    Layout.fillWidth: true
                    Layout.preferredWidth: 480
                    Layout.maximumWidth: 640
                    Layout.minimumWidth: 0
                    onLoaded: item.preferences = tablet.preferences
                }
                Item { visible: media.visible; Layout.fillWidth: true; Layout.preferredWidth: 1 }

                Controls.ToolButton {
                    objectName: "static-layout"
                    visible: !tablet.padOnly
                    text: tablet.touchLayout ? qsTr("PC") : qsTr("Touch keyboard")
                    focusPolicy: Qt.NoFocus
                    onClicked: tablet.layoutRequested()
                }
                StatusGroup {
                    preferences: tablet.preferences
                    surface: frame
                    visible: tablet.leased && !tablet.privateTyping && !!tablet.preferences?.showIndicators
                }
                Controls.ToolButton {
                    id: settingsButton
                    objectName: "static-settings"
                    Accessible.name: qsTr("Settings")
                    icon.name: "configure"
                    icon.source: "icons/settings.svg"
                    display: Controls.AbstractButton.IconOnly
                    focusPolicy: Qt.NoFocus
                    onClicked: tablet.settingsRequested()
                    onPressAndHold: tablet.optionsRequested(this)
                    KeyboardIcon {
                        visible: tablet.privateTyping && !tablet.touchLayout
                        fallback: "icons/private-typing.svg"
                        color: palette.buttonText
                        width: 14
                        height: width
                        anchors.top: parent.top
                        anchors.right: parent.right
                        Accessible.name: qsTr("Private typing")
                    }
                }
            }

            DesktopDeck {
                id: deck
                Layout.fillWidth: true
                Layout.fillHeight: true
                nativePanel: tablet.nativePanel
                keycaps: tablet.keycaps
                padOnly: tablet.padOnly
                compactPad: tablet.compactPad
                touchLayout: tablet.touchLayout
                touchCorrection: !!tablet.preferences?.touchCorrection && !tablet.privateTyping
                sarGrip: tablet.leased && !!tablet.preferences?.sarGrip
                letterScale: tablet.letterScale
                keyboardFraction: tablet.keyboardFraction
                clipboardAvailable: tablet.clipboardAvailable
                onKeyPressed: tablet.preferences.playStaticKey()
                onClipboardRequested: tablet.clipboardRequested()
                onShareRequested: percent => tablet.shareRequested(percent)
            }
        }
    }
}
