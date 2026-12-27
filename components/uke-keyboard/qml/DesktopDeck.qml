pragma ComponentBehavior: Bound

import QtCore
import QtQuick
import QtQuick.Layouts

Item {
    id: deck

    required property var nativePanel
    required property list<string> keycaps
    property bool touchLayout: false
    property bool touchCorrection: true
    property bool sarGrip: false
    property real keyboardFraction: 0
    readonly property alias keyboardHost: touchHost
    readonly property alias pcSettings: preferences
    readonly property int gap: Math.max(2, Math.min(6, Math.round(Math.min(width / 340, height / 165))))
    Loader {
        id: indicators
        active: deck.visible && !deck.touchLayout && Qt.platform.pluginName.startsWith("wayland")
        source: "DesktopLocks.qml"
    }
    property int lockMask: indicators.item ? indicators.item.mask : 0
    property bool fnLocked: false
    property real letterScale: 1
    DesktopActions {
        id: buttons
        actionSlots: preferences.actionSlots
    }
    readonly property var mediaKeys: [null].concat(buttons.assignments.slice(0, 12))
    property bool shiftHeld: false
    property bool rightShiftHeld: false
    property bool alternateHeld: false

    property bool leftCtrl: false
    property bool rightCtrl: false
    property bool leftMeta: false
    readonly property bool metaHeld: leftMeta
    readonly property bool ctrlHeld: leftCtrl || rightCtrl
    property int hintSerial: 0
    property var metaHints: ({})
    readonly property var editing: ({
        A: qsTr("Select all"), C: qsTr("Copy"), V: qsTr("Paste"),
        X: qsTr("Cut"), Z: qsTr("Undo"), Y: qsTr("Redo"),
        F: qsTr("Find"), S: qsTr("Save"), P: qsTr("Print")
    })
    readonly property var specialKeys: ({
        1: Qt.Key_Escape, 14: Qt.Key_Backspace, 15: Qt.Key_Tab, 28: Qt.Key_Return,
        57: Qt.Key_Space, 99: Qt.Key_Print, 102: Qt.Key_Home, 103: Qt.Key_Up,
        104: Qt.Key_PageUp, 105: Qt.Key_Left, 106: Qt.Key_Right, 107: Qt.Key_End,
        108: Qt.Key_Down, 109: Qt.Key_PageDown, 110: Qt.Key_Insert, 111: Qt.Key_Delete
    })
    function shortcutHint(code) {
        if (shiftHeld || rightShiftHeld || alternateHeld || altHeld || ctrlHeld === metaHeld)
            return ""
        const letter = (keycaps[code * 4] || "").toUpperCase()
        if (ctrlHeld)
            return editing[letter] || ""
        const qtKey = specialKeys[code] || (code >= 59 && code <= 68 ? Qt.Key_F1 + code - 59
            : code === 87 ? Qt.Key_F11 : code === 88 ? Qt.Key_F12 : letter.charCodeAt(0))
        return metaHints[qtKey] || ""
    }
    property bool altHeld: false
    onMetaHeldChanged: {
        hintSerial++
        metaHints = ({})
        if (metaHeld)
            hintDelay.restart()
        else
            hintDelay.stop()
    }
    Timer {
        id: hintDelay
        interval: 300
        onTriggered: if (deck.metaHeld && deck.visible && !deck.touchLayout)
            deck.nativePanel.requestDesktopHints(deck.hintSerial)
    }

    readonly property var functionKeys: [
        [1, "Esc"], [59, "F1"], [60, "F2"], [61, "F3"], [62, "F4"],
        [63, "F5"], [64, "F6"], [65, "F7"], [66, "F8"], [67, "F9"],
        [68, "F10"], [87, "F11"], [88, "F12"]
    ]
    readonly property var typingRows: [
        [[41], [2], [3], [4], [5], [6], [7], [8], [9], [10], [11], [12], [13], [14, qsTr("Backspace"), 1.6, "backspace"]],
        [[15, "Tab", 1.4, "tab"], [16], [17], [18], [19], [20], [21], [22], [23], [24], [25], [26], [27]].concat(preferences.ansi ? [[43, undefined, 1.5]] : []),
        [[58, "Caps", 1.6, "caps-lock"], [30], [31], [32], [33], [34], [35], [36], [37], [38], [39], [40]].concat(preferences.ansi ? [] : [[43]]),
        [[42, "Shift", preferences.ansi ? 2.7 : 1.7, "shift"], [86], [44], [45], [46], [47], [48], [49], [50], [51], [52], [53], [54, "Shift", 2.1, "shift"]].filter(key => key[0] !== 86 || !preferences.ansi),
        [[29, "Ctrl", 1.4], [125, "Super", 1.4, "super"], [56, "Alt", 1.4], [57, "", 6.3],
         [100, "AltGr", 1.4], [0, "Fn", 1.4], [127, qsTr("Menu"), 1.4, "menu"], [97, "Ctrl", 1.4]]
    ]
    readonly property var navigationRows: [
        [[110, "Ins"], [102, "Home"], [104, "PgUp"]],
        [[111, "Del"], [107, "End"], [109, "PgDn"]],
        [[99, "PrtSc"], [70, "ScrLk"], [119, "Pause"]]
    ]

    readonly property var numberKeys: [
        [69, "Num", 0, 0], [98, "÷", 1, 0], [55, "×", 2, 0], [74, "−", 3, 0],
        [71, "7", 0, 1], [72, "8", 1, 1], [73, "9", 2, 1], [78, "+", 3, 1, 1, 2],
        [75, "4", 0, 2], [76, "5", 1, 2], [77, "6", 2, 2],
        [79, "1", 0, 3], [80, "2", 1, 3], [81, "3", 2, 3], [96, qsTr("Enter"), 3, 3, 1, 2],
        [82, "0", 0, 4, 2], [83, ".", 2, 4]
    ]

    function label(code, fallback) {
        if (fallback !== undefined)
            return fallback
        const base = keycaps[code * 4] || ""
        const caps = (lockMask & 1) !== 0 && base.toUpperCase() !== base.toLowerCase() && !alternateHeld
        const level = ((shiftHeld || rightShiftHeld) !== caps ? 1 : 0) + (alternateHeld ? 2 : 0)
        return keycaps[code * 4 + level] || keycaps[code * 4] || ""
    }

    signal keyPressed()
    function press(code, pressed) {
        if (pressed) keyPressed()
        if (code === 42)
            shiftHeld = pressed
        else if (code === 54)
            rightShiftHeld = pressed
        else if (code === 100)
            alternateHeld = pressed
        else if (code === 29)
            leftCtrl = pressed
        else if (code === 97)
            rightCtrl = pressed
        else if (code === 56)
            altHeld = pressed
        else if (code === 125)
            leftMeta = pressed
        else if (code === 0) {
            if (pressed) fnLocked = !fnLocked
            return
        }
        nativePanel.desktopKey(code, pressed)
    }

    // Control saves the same PCKeyboard group in another process. Refresh
    // only on its D-Bus change signal, including already visible surfaces.
    Connections {
        target: deck.nativePanel
        ignoreUnknownSignals: true
        function onDesktopHintsReady(serial, pairs) {
            if (!deck.metaHeld || deck.hintSerial !== serial)
                return
            const result = {}
            for (let i = 0; i + 1 < pairs.length; i += 2)
                result[pairs[i]] = pairs[i + 1]
            deck.metaHints = result
        }
        function onUkePreferencesChanged() {
            preferences.sync()
            preferences.actionSlots = String(preferences.value("actionSlots", ""))
            for (const key of ["functionRow", "navigation", "modifiers", "ansi", "numberPad"]) {
                const saved = preferences.value(key, preferences[key])
                preferences[key] = saved === true || saved === "true"
            }
        }
    }

    Settings {
        id: preferences
        category: "PCKeyboard"
        property string actionSlots: ""
        property bool ansi: false
        property bool numberPad: false
        property bool functionRow: true
        property bool navigation: true
        property bool modifiers: true
    }

    readonly property bool isStatic: keyboardFraction > 0
    readonly property bool reversed: touchpad.settings.padAbove
    readonly property alias padSettings: touchpad.settings
    property bool clipboardAvailable: false
    signal clipboardRequested()
    signal shareRequested(int percent)

    property bool padOnly: false
    property bool compactPad: false
    readonly property real fraction: padOnly ? 0 : compactPad ? 0.70
        : divider.dragging ? divider.editing / 100
        : isStatic ? Math.max(0.4, Math.min(0.7, keyboardFraction)) : 0.66
    readonly property real innerHeight: Math.max(0, height - divider.height)

    ColumnLayout {
        id: keys
        objectName: "pc-keys"
        readonly property bool joinKeyContacts: !deck.touchLayout
        readonly property bool contactSafe: deck.touchCorrection && !deck.touchLayout
        readonly property bool contactUseSar: deck.sarGrip
        readonly property bool contactSar: contactSafe && contactUseSar && visible
        readonly property string contactContext: [preferences.ansi, preferences.numberPad,
            preferences.functionRow, preferences.navigation].join("/")
        readonly property Item contactLayout: contactSafe ? keys : null
        readonly property Item floatingKeys: !deck.isStatic && !deck.touchLayout ? keys : null
        Component.onCompleted: deck.nativePanel?.watchKeyContacts?.(keys)
        visible: !deck.padOnly
        y: deck.reversed ? touchpad.height + divider.height : 0
        width: deck.width
        height: Math.round(deck.innerHeight * deck.fraction)
        spacing: deck.gap

        Item {
            id: touchHost
            visible: deck.touchLayout
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 0
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.preferredHeight: 1
            visible: !deck.touchLayout && preferences.functionRow
            spacing: deck.gap

            Repeater {
                model: preferences.functionRow ? deck.functionKeys : []
                DesktopKey {
                    required property var modelData
                    objectName: "pc-key-" + modelData[0]
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.preferredWidth: 1
                    required property int index
                    readonly property var media: deck.fnLocked && index > 0 ? deck.mediaKeys[index] : null
                    property int downCode: 0
                    hint: media ? "" : deck.shortcutHint(modelData[0])
                    caption: media ? media[1] : modelData[1]
                    symbol: media ? "icons/" + media[2] + ".svg" : ""
                    onChanged: pressed => {
                        if (pressed)
                            downCode = media ? media[0] : modelData[0]
                        deck.press(downCode, pressed)
                    }
                }
            }
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: !deck.touchLayout
            Layout.preferredHeight: 5
            spacing: 2 * deck.gap

            Item {
                id: typingArea
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredWidth: 15
                readonly property real enterTopWidth: preferences.ansi ? 0 : width * 0.12
                readonly property real enterLowerWidth: width * (preferences.ansi ? 0.15 : 0.09)
                property Item tabRow
                property Item capsRow

                ColumnLayout {
                    id: typingLayout
                    anchors.fill: parent
                    spacing: deck.gap

                    Repeater {
                        model: deck.typingRows
                        onItemAdded: (index, item) => {
                            if (index === 1)
                                typingArea.tabRow = item
                            else if (index === 2)
                                typingArea.capsRow = item
                        }
                        RowLayout {
                            id: typingRow
                            required property int index
                            required property var modelData
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            Layout.preferredHeight: 1
                            Layout.rightMargin: index === 1 && !preferences.ansi ? typingArea.enterTopWidth + spacing
                                : index === 2 ? typingArea.enterLowerWidth + spacing : 0
                            spacing: deck.gap
                            Repeater {
                                model: typingRow.modelData.filter(key => key[0] === 0 ? preferences.functionRow
                                    : preferences.modifiers || ![29, 56, 97, 100, 125, 127].includes(key[0]))
                                DesktopKey {
                                    required property var modelData
                                    objectName: modelData[0] === 0 ? "pc-fn" : "pc-key-" + modelData[0]
                                    Layout.fillWidth: true
                                    Layout.fillHeight: true
                                    Layout.preferredWidth: modelData[2] || 1
                                    latched: modelData[0] === 0 ? deck.fnLocked : modelData[0] === 58 && (deck.lockMask & 1) !== 0
                                    hint: modelData[0] === 0 ? "" : deck.shortcutHint(modelData[0])
                                    letterScale: deck.letterScale
                                    caption: deck.label(modelData[0], modelData[1])
                                    symbol: modelData[3] ? "icons/" + modelData[3] + ".svg" : ""
                                    readonly property bool printableContact: modelData[1] === undefined
                                    enabled: modelData[1] !== undefined || caption.length > 0
                                    onChanged: pressed => deck.press(modelData[0], pressed)
                                }
                            }
                        }
                    }
                }

                DesktopKey {
                    objectName: "pc-key-28"
                    anchors.right: parent.right
                    visible: !!typingArea.tabRow && !!typingArea.capsRow
                    y: preferences.ansi ? (typingArea.capsRow ? typingArea.capsRow.y : 0)
                        : typingArea.tabRow ? typingArea.tabRow.y : 0
                    height: typingArea.capsRow ? typingArea.capsRow.y + typingArea.capsRow.height - y : 0
                    width: preferences.ansi ? typingArea.enterLowerWidth : typingArea.enterTopWidth
                    isoShoulder: width - typingArea.enterLowerWidth
                    hint: deck.shortcutHint(28)
                    isoStepHeight: !preferences.ansi && typingArea.tabRow ? typingArea.tabRow.height : 0
                    caption: qsTr("Enter")
                    symbol: "icons/enter.svg"
                    onChanged: pressed => deck.press(28, pressed)
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredWidth: 3.8
                visible: preferences.navigation
                spacing: deck.gap
                Repeater {
                    model: preferences.navigation ? deck.navigationRows : []
                    RowLayout {
                        id: navRow
                        required property var modelData
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Layout.preferredHeight: 1
                        spacing: deck.gap
                        Repeater {
                            model: navRow.modelData
                            DesktopKey {
                                required property var modelData
                                objectName: "pc-key-" + modelData[0]
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                Layout.preferredWidth: 1
                                latched: modelData[0] === 70 && (deck.lockMask & 4) !== 0
                                hint: deck.shortcutHint(modelData[0])
                                caption: modelData[1]
                                onChanged: pressed => deck.press(modelData[0], pressed)
                            }
                        }
                    }
                }

                RowLayout {
                    objectName: "pc-arrow-row"
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.preferredHeight: 1
                    spacing: deck.gap

                    ArrowKey { code: 105; caption: qsTr("Left arrow"); symbol: "icons/arrow-left.svg" }
                    ColumnLayout {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Layout.preferredWidth: 1
                        spacing: 2
                        ArrowKey { code: 103; caption: qsTr("Up arrow"); symbol: "icons/arrow-up.svg" }
                        ArrowKey { code: 108; caption: qsTr("Down arrow"); symbol: "icons/arrow-down.svg" }
                    }
                    ArrowKey { code: 106; caption: qsTr("Right arrow"); symbol: "icons/arrow-right.svg" }
                }
            }

            Item {
                id: numberPad
                visible: preferences.numberPad
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredWidth: 4
                readonly property real columnStep: (width + deck.gap) / 4
                readonly property real rowStep: (height + deck.gap) / 5
                Repeater {
                    model: preferences.numberPad && !deck.touchLayout ? deck.numberKeys : []
                    DesktopKey {
                        required property var modelData
                        objectName: "pc-key-" + modelData[0]
                        x: Math.round(numberPad.columnStep * modelData[2])
                        y: Math.round(numberPad.rowStep * modelData[3])
                        width: Math.round(numberPad.columnStep * (modelData[2] + (modelData[4] || 1))) - x - deck.gap
                        height: Math.round(numberPad.rowStep * (modelData[3] + (modelData[5] || 1))) - y - deck.gap
                        caption: modelData[1]
                        symbol: modelData[0] === 96 ? "icons/enter.svg" : ""
                        latched: modelData[0] === 69 && (deck.lockMask & 2) !== 0
                        onChanged: pressed => deck.press(modelData[0], pressed)
                    }
                }
            }
        }

    }

    Item {
        id: divider
        objectName: "pc-divider"
        width: deck.width
        visible: !deck.padOnly && !deck.compactPad
        height: !visible ? 0 : deck.isStatic ? 20 : 4
        y: deck.reversed ? touchpad.height : keys.height
        property int editing: 55
        readonly property bool dragging: splitDrag.active
        Rectangle {
            anchors.centerIn: parent
            height: 4
            width: Math.min(parent.width * 0.25, 120)
            radius: 2
            color: divider.dragging ? palette.highlight : palette.mid
            visible: deck.isStatic
        }
        DragHandler {
            id: splitDrag
            enabled: deck.isStatic && divider.visible
            target: null
            xAxis.enabled: false
            property real origin: 0
            onActiveChanged: {
                if (active) {
                    origin = deck.keyboardFraction
                    divider.editing = Math.round(origin * 100)
                } else if (enabled) {
                    deck.shareRequested(divider.editing)
                }
            }
            onActiveTranslationChanged: if (active) {
                const f = origin + (deck.reversed ? -1 : 1) * activeTranslation.y / Math.max(1, deck.innerHeight)
                divider.editing = Math.max(40, Math.min(70, Math.round(f * 100)))
            }
        }
    }

    DesktopTouchpad {
        id: touchpad
        objectName: "pc-touchpad-area"
        width: deck.width
        height: Math.max(0, deck.innerHeight - keys.height)
        y: deck.reversed ? 0 : keys.height + divider.height
        showSides: deck.isStatic && !deck.padOnly
        fullWidth: deck.padOnly
        sideActions: buttons.assignments.slice(12)
        clipboardAvailable: deck.clipboardAvailable
        onClipboardRequested: deck.clipboardRequested()
        nativePanel: deck.nativePanel
        buttonHeight: Math.max(19, Math.min(29, deck.height / 12))
    }

    component ArrowKey: DesktopKey {
        required property int code
        objectName: "pc-key-" + code
        hint: deck.shortcutHint(code)
        Layout.fillWidth: true
        Layout.fillHeight: true
        Layout.preferredWidth: 1
        Layout.preferredHeight: 1
        onChanged: pressed => deck.press(code, pressed)
    }
}
