pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.VirtualKeyboard

Item {
    id: navigator
    objectName: "gamepad-navigation"

    required property var inputPanel
    required property var clipboardPicker
    required property var languagePicker
    signal dismissRequested()
    signal clipboardRequested()

    property int direction: 0
    property bool acceptHeld: false
    property bool backspaceHeld: false

    function overlay() {
        if (clipboardPicker?.visible)
            return clipboardPicker
        if (languagePicker?.visible)
            return languagePicker
        return null
    }

    function move(key, repeated) {
        const picker = overlay()
        if (picker) {
            picker.moveSelection(key === Qt.Key_Left || key === Qt.Key_Up ? -1 : 1)
            return
        }
        InputContext.priv.navigationKeyPressed(key, repeated)
        InputContext.priv.navigationKeyReleased(key, repeated)
    }

    function alternates() {
        for (const item of inputPanel.keyboard.children) {
            if (item.objectName === "alternativeKeys" && item.active)
                return item
        }
        return null
    }

    function reset() {
        repeat.stop()
        direction = 0
        const keyboard = inputPanel ? inputPanel.keyboard : null
        if (acceptHeld || backspaceHeld) {
            InputContext.inputEngine.virtualKeyCancel()
            if (keyboard)
                keyboard.activeKey = null
        }
        const menu = keyboard ? alternates() : null
        if (menu)
            menu.close()
        acceptHeld = false
        backspaceHeld = false
        if (keyboard)
            keyboard.navigationModeActive = false
    }

    function accept(pressed) {
        if (!pressed && acceptHeld) {
            acceptHeld = false
            InputContext.priv.navigationKeyReleased(Qt.Key_Return, false)
            return
        }
        if (!pressed)
            return
        const picker = overlay()
        if (picker) {
            picker.activateSelection()
        } else {
            acceptHeld = true
            InputContext.priv.navigationKeyPressed(Qt.Key_Return, false)
        }
    }

    function input(name, pressed) {
        const key = { left: Qt.Key_Left, right: Qt.Key_Right, up: Qt.Key_Up, down: Qt.Key_Down }[name]
        if (key !== undefined) {
            if (pressed) {
                direction = key
                move(key, false)
                repeat.restart()
            } else if (direction === key) {
                direction = 0
                repeat.stop()
            }
            return
        }
        if (name === "accept") {
            accept(pressed)
            return
        }
        if (name === "backspace" && !pressed && backspaceHeld) {
            backspaceHeld = false
            InputContext.inputEngine.virtualKeyRelease(Qt.Key_Backspace, "", Qt.NoModifier)
            return
        }
        if (!pressed)
            return
        const picker = overlay()
        if (picker) {
            if (name === "back" || name === "dismiss" || name === "extra")
                picker.close()
            return
        }
        switch (name) {
        case "back": {
            const menu = alternates()
            if (menu) {
                menu.close()
                break
            }
            dismissRequested()
            break
        }
        case "dismiss":
            dismissRequested()
            break
        case "extra":
            clipboardRequested()
            break
        case "shift":
            InputContext.priv.shiftHandler.toggleShift()
            break
        case "symbols":
            inputPanel.keyboard.symbolMode = !inputPanel.keyboard.symbolMode
            break
        case "language":
            inputPanel.keyboard.changeInputLanguage(false)
            break
        case "backspace":
            backspaceHeld = InputContext.inputEngine.virtualKeyPress(Qt.Key_Backspace, "", Qt.NoModifier, true)
            break
        case "space":
            InputContext.inputEngine.virtualKeyClick(Qt.Key_Space, " ", Qt.NoModifier)
            break
        case "enter":
            InputContext.inputEngine.virtualKeyClick(Qt.Key_Return, "", Qt.NoModifier)
            break
        }
    }

    Timer {
        id: repeat
        interval: 180
        repeat: true
        onTriggered: navigator.move(navigator.direction, true)
    }

    Component.onDestruction: reset()
}
