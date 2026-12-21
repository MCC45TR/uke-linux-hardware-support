// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as App

Item {
    width: 870
    height: 820
    function i18n(text) { return text }

    QtObject {
        id: backend
        property bool readOnly: false
        property bool simulation: false
        property bool saved: false
        property int changes: 0
        property var extra: ({ dragLock: false, touchpadWidth: 56, showNumbers: false, staticPercent: 69,
                               keyPreview: false, slideToHide: true, showAlternativeHints: false,
                               showWordSuggestions: false, ansi: false, numberPad: false })
        function keyboardPreferences() {
            return Object.assign({}, extra, { showTab: saved, ukeSelected: true, mode: 1,
                     vibrationEnabled: true, diacriticsPopupEnabled: true })
        }
        function setKeyboardPreference(key, value) {
            if ((key !== "showTab" && extra[key] === undefined) || readOnly || simulation)
                throw new Error("Unexpected settings change: " + key)
            if (key === "showTab") saved = value
            else extra[key] = value
            changes++
            return true
        }
    }

    App.KeyboardPage { id: page; anchors.fill: parent }

    TestCase {
        name: "TabPreference"
        when: windowShown

        function test_groups() {
            const category = findChild(page, "keyboard-options-category")
            const numbers = findChild(page, "keyboard-showNumbers")
            const home = findChild(page, "keyboard-showHomeEnd")
            verify(numbers && home && !home.enabled)
            numbers.toggle()
            tryCompare(home, "enabled", true)
            for (const width of [370, 870]) {
                page.parent.width = width
                for (const [index, key] of [[1,"keyOpacity"],[2,"staticPercent"],[3,"touchpadWidth"],[4,"functionRow"]]) {
                    category.currentIndex = index
                    tryVerify(() => !!findChild(page, "keyboard-" + key))
                    wait(10)
                    verify(!findChild(page, "keyboard-showNumbers"))
                    const control = findChild(page, "keyboard-" + key)
                    verify(control.width > 0 && control.width <= width)
                }
            }
            category.currentIndex = 3
            const lock = findChild(page, "keyboard-dragLock")
            lock.toggle()
            tryCompare(lock, "checked", true)
            compare(backend.extra.dragLock, true)
            const pad = findChild(page, "keyboard-touchpadWidth")
            pad.forceActiveFocus()
            keyClick(Qt.Key_Right)
            tryCompare(pad, "value", 57)
            compare(backend.extra.touchpadWidth, 57)
            category.currentIndex = 0
            backend.changes = 0
        }

        function test_keyboardOptions() {
            const category = findChild(page, "keyboard-options-category")
            const initialWrites = backend.changes
            for (const [index, key, initial] of [[0, "slideToHide", true], [1, "keyPreview", false],
                                                 [0, "showAlternativeHints", false],
                                                 [0, "showWordSuggestions", false],
                                                 [4, "ansi", false], [4, "numberPad", false]]) {
                category.currentIndex = index
                const toggle = findChild(page, "keyboard-" + key)
                verify(!!toggle, key)
                compare(toggle.checked, initial)
                const writes = backend.changes
                toggle.toggle()
                compare(backend.extra[key], !initial)
                category.currentIndex = 2
                category.currentIndex = index
                compare(findChild(page, "keyboard-" + key).checked, !initial)
                compare(backend.changes, writes + 1)
            }
            category.currentIndex = 2
            const share = findChild(page, "keyboard-staticPercent")
            compare(share.from, 40)
            compare(share.to, 70)
            share.forceActiveFocus()
            keyClick(Qt.Key_Right)
            tryCompare(share, "value", 70)
            compare(backend.extra.staticPercent, 70)
            category.currentIndex = 0
            category.currentIndex = 2
            compare(findChild(page, "keyboard-staticPercent").value, 70)
            compare(backend.changes, initialWrites + 7)
            category.currentIndex = 0
            backend.changes = 0
        }

        function test_toggleAndPointerEachSaveOnce() {
            const toggle = findChild(page, "normalTabSwitch")
            verify(toggle !== null && !toggle.checked)
            compare(backend.changes, 0)

            // Accessibility can change checked without a pointer event.
            toggle.toggle()
            tryCompare(backend, "saved", true)
            compare(backend.changes, 1)

            backend.saved = false
            page.refresh()
            compare(toggle.checked, false)
            compare(backend.changes, 1)

            mouseClick(toggle)
            tryCompare(backend, "saved", true)
            compare(backend.changes, 2)

            backend.readOnly = true
            verify(!toggle.enabled)
            backend.saved = false
            page.refresh()
            compare(backend.changes, 2)
        }
    }
}
