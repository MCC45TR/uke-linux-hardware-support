pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts

ColumnLayout {
    id: form
    required property var deck
    readonly property var pad: deck?.padSettings
    readonly property var pc: deck?.pcSettings
    spacing: 1

    component Toggle: Controls.SwitchDelegate {
        required property string key
        property var store: form.pad
        objectName: "desktop-setting-" + key
        Layout.fillWidth: true
        checked: !!store?.[key]
        onClicked: {
            if (!store) return
            if (key === "fitSideControls" && checked) store.sideControls = true
            if (key === "sideControls" && !checked) store.fitSideControls = false
            store[key] = checked
        }
    }

    Toggle { store: form.pc; key: "ansi"; text: qsTr("ANSI layout") }
    Toggle { store: form.pc; key: "numberPad"; text: qsTr("Number pad") }
    Toggle { store: form.pc; key: "functionRow"; text: qsTr("Function keys") }
    Toggle { store: form.pc; key: "navigation"; text: qsTr("Navigation keys") }
    Toggle { store: form.pc; key: "modifiers"; text: qsTr("Modifier row") }
    Controls.ToolSeparator { orientation: Qt.Horizontal; Layout.fillWidth: true }
    Toggle { key: "padAbove"; text: qsTr("Touchpad above keyboard") }
    Toggle { key: "sideControls"; text: qsTr("Side buttons") }
    Toggle { key: "fitSideControls"; text: qsTr("Fit touchpad between side buttons") }
    RowLayout {
        enabled: !form.pad?.fitSideControls
        Controls.Label { text: qsTr("Touchpad width") }
        Controls.Slider {
            objectName: "desktop-setting-touchpadWidth"
            Layout.fillWidth: true
            from: 40
            to: 100
            stepSize: 1
            value: Math.round((form.pad?.touchpadWidth ?? 0.56) * 100)
            Accessible.name: qsTr("Touchpad width")
            onMoved: form.pad.touchpadWidth = Math.round(value) / 100
        }
        Controls.Label { text: qsTr("%1%").arg(Math.round((form.pad?.touchpadWidth ?? 0.56) * 100)) }
    }
    RowLayout {
        Controls.Label { text: qsTr("Pointer speed") }
        Controls.Slider {
            Layout.fillWidth: true
            from: 0.4
            to: 3
            stepSize: 0.1
            value: form.pad?.pointerSpeed ?? 1
            Accessible.name: qsTr("Pointer speed")
            onMoved: form.pad.pointerSpeed = Math.round(value * 10) / 10
        }
        Controls.Label { text: qsTr("%1×").arg((form.pad?.pointerSpeed ?? 1).toFixed(1)) }
    }
    Toggle { key: "dragLock"; text: qsTr("Drag lock") }
    Toggle { key: "edgeMotion"; text: qsTr("Continue dragging at edges") }
    Toggle { key: "typingGuard"; text: qsTr("Typing guard") }
    Toggle { key: "naturalScrolling"; text: qsTr("Natural scrolling") }
    Controls.Label { text: qsTr("Touchpad buttons"); font.bold: true }
    RowLayout {
        Toggle { key: "leftButton"; text: qsTr("Left") }
        Toggle { key: "middleButton"; text: qsTr("Middle") }
        Toggle { key: "rightButton"; text: qsTr("Right") }
    }
}
