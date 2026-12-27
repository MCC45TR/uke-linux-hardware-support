pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts

ColumnLayout {
    id: form
    required property var preferences
    signal edited(var changes)
    spacing: 1

    component Toggle: SettingsSwitch {
        required property string key
        objectName: "desktop-setting-" + key
        Layout.fillWidth: true
        checked: !!form.preferences[key]
        onToggled: {
            const changes = {[key]: checked}
            if (key === "fitSideControls" && checked) changes.sideControls = true
            if (key === "sideControls" && !checked) changes.fitSideControls = false
            form.edited(changes)
        }
    }

    Toggle { key: "ansi"; text: qsTr("ANSI layout") }
    Toggle { key: "numberPad"; text: qsTr("Number pad") }
    Toggle { key: "functionRow"; text: qsTr("Function keys") }
    Toggle { key: "navigation"; text: qsTr("Navigation keys") }
    Toggle { key: "modifiers"; text: qsTr("Modifier row") }
    Controls.ToolSeparator { orientation: Qt.Horizontal; Layout.fillWidth: true }
    Toggle { key: "padAbove"; text: qsTr("Touchpad above keyboard") }
    Toggle { key: "sideControls"; text: qsTr("Side buttons") }
    Toggle { key: "fitSideControls"; text: qsTr("Fit touchpad between side buttons") }
    SettingsSlider {
        objectName: "desktop-setting-touchpadWidth"
        enabled: !form.preferences.fitSideControls
        label: qsTr("Touchpad width")
        low: 40
        high: 100
        current: Math.round(form.preferences.touchpadWidth * 100)
        onApplied: number => form.edited({touchpadWidth: number / 100})
    }
    SettingsSlider {
        objectName: "desktop-setting-pointerSpeed"
        label: qsTr("Pointer speed")
        low: 4
        high: 30
        current: Math.round(form.preferences.pointerSpeed * 10)
        displayText: qsTr("%1×").arg((preview / 10).toFixed(1))
        onApplied: number => form.edited({pointerSpeed: number / 10})
    }
    Toggle { key: "dragLock"; text: qsTr("Drag lock") }
    Toggle { key: "edgeMotion"; text: qsTr("Continue dragging at edges") }
    Toggle { key: "typingGuard"; text: qsTr("Typing guard") }
    Toggle { key: "naturalScrolling"; text: qsTr("Natural scrolling") }
    Controls.Label { text: qsTr("Touchpad buttons"); font.bold: true }
    GridLayout {
        columns: width >= 390 ? 3 : 1
        Layout.fillWidth: true
        Toggle { key: "leftButton"; text: qsTr("Left") }
        Toggle { key: "middleButton"; text: qsTr("Middle") }
        Toggle { key: "rightButton"; text: qsTr("Right") }
    }
}
