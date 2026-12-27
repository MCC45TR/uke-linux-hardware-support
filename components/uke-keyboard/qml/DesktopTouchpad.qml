pragma ComponentBehavior: Bound

import QtCore
import QtQuick
import QtQuick.Layouts

Item {
    id: touchpad

    required property var nativePanel
    property bool fullWidth: false
    property bool showSides: false
    property var sideActions: []
    property bool clipboardAvailable: false
    signal clipboardRequested()
    readonly property bool fitSides: showSides && preferences.sideControls && preferences.fitSideControls
    readonly property bool sideKeys: fitSides || (showSides && preferences.sideControls && preferences.touchpadWidth < 0.9)
    property real buttonHeight: 24
    readonly property alias settings: preferences

    // Control saves the same PCKeyboard group in another process. Refresh
    // only on its D-Bus change signal, including already visible surfaces.
    Connections {
        target: touchpad.nativePanel
        ignoreUnknownSignals: true
        function onUkePreferencesChanged() {
            preferences.sync()
            for (const key of ["typingGuard", "naturalScrolling", "dragLock", "edgeMotion", "sideControls", "fitSideControls", "padAbove", "leftButton", "middleButton", "rightButton"]) {
                const saved = preferences.value(key, preferences[key])
                preferences[key] = saved === true || saved === "true"
            }
            const speed = Number(preferences.value("pointerSpeed", preferences.pointerSpeed))
            const fraction = Number(preferences.value("touchpadWidth", preferences.touchpadWidth))
            if (Number.isFinite(speed))
                preferences.pointerSpeed = Math.max(0.4, Math.min(3, speed))
            if (Number.isFinite(fraction))
                preferences.touchpadWidth = Math.max(0.4, Math.min(1, fraction))
        }
    }

    Settings {
        id: preferences
        category: "PCKeyboard"
        property bool typingGuard: true
        property bool naturalScrolling: false
        property bool dragLock: false
        property bool edgeMotion: true
        property bool sideControls: true
        property bool fitSideControls: false
        property bool padAbove: false
        property real pointerSpeed: 1.0
        property real touchpadWidth: 0.56
        property bool leftButton: true
        property bool middleButton: false
        property bool rightButton: true
    }

    component Actions: ColumnLayout {
        id: actions
        required property int first
        readonly property var items: touchpad.sideActions.slice(first, first + 3).filter(a => a[2] !== "hidden")
        spacing: 4
        visible: touchpad.sideKeys
        width: Math.max(0, Math.min(76, padArea.x - 6))
        height: Math.min(216, touchpad.height)
        anchors.verticalCenter: parent.verticalCenter
        Repeater {
            model: actions.visible ? actions.items : []
            DesktopKey {
                required property var modelData
                property int downCode: 0
                objectName: "pad-" + modelData[2]
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredHeight: 1
                symbol: "icons/" + modelData[2] + ".svg"
                caption: modelData[1]
                enabled: modelData[0] !== 0 || touchpad.clipboardAvailable
                opacity: enabled ? 1 : 0.45
                onChanged: pressed => {
                    if (!pressed) {
                        if (downCode !== 0)
                            touchpad.nativePanel.desktopKey(downCode, false)
                        downCode = 0
                    } else if (modelData[0] === 0) {
                        touchpad.clipboardRequested()
                    } else if (modelData[0] === 46 || modelData[0] === 47) {
                        touchpad.nativePanel.desktopShortcut(modelData[0])
                    } else {
                        downCode = modelData[0]
                        touchpad.nativePanel.desktopKey(downCode, true)
                    }
                }
            }
        }
    }

    Actions { first: 0; x: Math.floor((padArea.x - width) / 2) }
    Actions { first: 3; x: parent.width - Math.floor((padArea.x + width) / 2) }

    ColumnLayout {
        id: padArea
        anchors.horizontalCenter: parent.horizontalCenter
        height: parent.height
        objectName: "pad-surface"
        width: touchpad.fullWidth ? parent.width : touchpad.fitSides ? Math.max(1, parent.width - 2 * Math.min(82, Math.floor(parent.width / 5)))
            : Math.max(1, Math.round(parent.width * Math.max(0.4, Math.min(1, preferences.touchpadWidth))))
        spacing: 3

        Rectangle {
            objectName: "pc-touchpad"
            Layout.fillWidth: true
            Layout.fillHeight: true
            radius: 6
            color: palette.base
            border.color: palette.mid
            Accessible.role: Accessible.Pane
            Accessible.name: qsTr("Touchpad")

            MultiPointTouchArea {
                anchors.fill: parent
                mouseEnabled: false
                minimumTouchPoints: 1
                maximumTouchPoints: 5
                touchPoints: [TouchPoint { id: one }, TouchPoint { id: two }, TouchPoint { id: three }, TouchPoint { id: four }, TouchPoint { id: five }]

                Timer {
                    id: dragRelease
                    // A short tap ends a latched drag immediately. Keep a finite
                    // fail-safe if the user walks away with a button down.
                    property bool pendingTap: false
                    interval: pendingTap ? 240 : preferences.dragLock ? 2500 : 300
                    onTriggered: touchpad.nativePanel.cancelDesktopTouch()
                }

                Timer {
                    id: holdDrag
                    interval: 420
                    onTriggered: touchpad.nativePanel.holdDesktopTouch()
                }

                FrameAnimation {
                    id: edgeFrame
                    running: false
                    onTriggered: if (!preferences.edgeMotion || !touchpad.nativePanel.desktopEdgeFrame(frameTime))
                        stop()
                }

                function resetPad() {
                    holdDrag.stop()
                    edgeFrame.stop()
                    dragRelease.stop()
                    // Loader can hide the pad before applying its initial properties.
                    touchpad.nativePanel?.cancelDesktopTouch()
                }

                function updatePad() {
                    const contacts = []
                    for (const point of [one, two, three, four, five]) {
                        if (point.pressed)
                            contacts.push(point.pointId, point.x, point.y)
                    }
                    dragRelease.stop()
                    const status = touchpad.nativePanel.desktopTouch(contacts, width, height, preferences.typingGuard,
                            preferences.naturalScrolling, preferences.pointerSpeed)
                    holdDrag.running = (status & 4) !== 0
                    edgeFrame.running = preferences.edgeMotion && (status & 2) !== 0
                    dragRelease.pendingTap = (status & 8) !== 0
                    if ((status & 9) !== 0)
                        dragRelease.start()
                }

                onGestureStarted: gesture => gesture.grab()
                onPressed: {
                    holdDrag.stop()
                    updatePad()
                }
                onUpdated: updatePad()
                onReleased: updatePad()
                function resized() {
                    if (holdDrag.running || edgeFrame.running || dragRelease.running
                            || one.pressed || two.pressed || three.pressed || four.pressed || five.pressed)
                        resetPad()
                }
                onWidthChanged: resized()
                onHeightChanged: resized()
                onCanceled: resetPad()
                onVisibleChanged: if (!visible) resetPad()
                Component.onDestruction: touchpad.nativePanel.cancelDesktopTouch()
            }
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: false
            Layout.preferredHeight: touchpad.buttonHeight
            visible: preferences.leftButton || preferences.middleButton || preferences.rightButton
            spacing: 3
            Repeater {
                model: [
                    { code: 272, name: qsTr("Left click"), icon: "mouse-left", enabled: preferences.leftButton },
                    { code: 274, name: qsTr("Middle click"), icon: "mouse-middle", enabled: preferences.middleButton },
                    { code: 273, name: qsTr("Right click"), icon: "mouse-right", enabled: preferences.rightButton }
                ].filter(button => button.enabled)
                DesktopKey {
                    required property var modelData
                    objectName: "pc-button-" + modelData.code
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.preferredWidth: 1
                    caption: modelData.name
                    symbol: "icons/" + modelData.icon + ".svg"
                    onChanged: pressed => touchpad.nativePanel.desktopButton(modelData.code, pressed)
                }
            }
        }
    }
}
