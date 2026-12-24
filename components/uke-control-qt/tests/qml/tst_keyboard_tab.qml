// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as App

Item {
    width: 870
    height: 820
    function i18n(text) {
        const tr = { "Show the virtual keyboard": "Sanal klavyeyi göster",
                     "Touch, tablet and mouse": "Dokunmatik, tablet ve fare ile",
                     "Languages and typing": "Diller ve yazma",
                     "Layout and size": "Düzen ve boyut",
                     "Touchpad": "Dokunmatik yüzey",
                     "Hold delay (ms)": "Basım gecikmesi (ms)" }
        return tr[text] ?? text
    }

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
    Component { id: routedPage; App.KeyboardPage { width: 360; height: 340 } }

    TestCase {
        name: "TabPreference"
        when: windowShown
        function cleanup() {
            page.sectionId = ""
            page.parent.width = 870
            backend.readOnly = false
        }

        function test_adaptiveRows() {
            page.sectionId = "languages"
            const previous = page.parent.width
            const writes = backend.changes
            const mode = findChild(page, "keyboard-display-mode")
            const delay = findChild(page, "keyboard-hold-delay")
            const displayLabel = findChild(page, "keyboard-display-label")
            const delayLabel = findChild(page, "keyboard-delay-label")
            const size = displayLabel.font.pixelSize
            const delaySize = delayLabel.font.pixelSize
            try {
                // Font metrics differ between the desktop and the ARM build root.
                // At normal size only one row may need the full width.
                for (const [width, large] of [[360, false], [870, false], [360, true]]) {
                    page.parent.width = width
                    tryCompare(page, "width", width)
                    for (const [label, field] of [[displayLabel, mode], [delayLabel, delay]]) {
                        if (large) {
                            // Make the label alone wider than the available space.
                            label.font.pixelSize = Math.ceil(label.font.pixelSize * width /
                                                           Math.max(1, label.implicitWidth)) + 4
                            tryVerify(() => label.implicitWidth > label.parent.width)
                        }
                        const stacked = () => field.y >= label.y + label.height
                        const beside = () => field.y < label.y + label.height &&
                                             label.y < field.y + field.height
                        tryVerify(() => {
                            if (large) return stacked()
                            if (width === 870) return beside()
                            return stacked() || (beside() && label.width >= Math.floor(label.implicitWidth))
                        }, 1500, field.objectName + " at " + width + ", large=" + large)
                        tryVerify(() => label.width >= Math.min(label.parent.width, Math.floor(label.implicitWidth)))
                        tryVerify(() => field.width > 0 && field.x >= 0 &&
                               field.x + field.width <= label.parent.width + 1)
                    }
                    compare(mode.currentIndex, 1)
                    compare(delay.value, 600)
                    compare(backend.changes, writes)
                }
            } finally {
                page.parent.width = previous
                displayLabel.font.pixelSize = size
                delayLabel.font.pixelSize = delaySize
            }
        }

        function test_discoverableSections() {
            const writes = backend.changes
            const sections = ["languages", "layout", "appearance", "static", "touchpad", "pc"]
            page.parent.width = 360
            compare(page.sectionId, "")
            verify(!findChild(page, "keyboard-options-category"))
            verify(!findChild(page, "keyboard-touchpadWidth"))
            for (const id of sections) {
                const row = findChild(page, "keyboard-section-" + id)
                verify(row && row.visible && row.text.length > 0, id)
                tryVerify(() => row.width > 0 && row.width <= page.width)
                verify(row.Accessible.expandable && !row.Accessible.expanded)
                row.forceActiveFocus()
                keyClick(Qt.Key_Space)
                compare(page.sectionId, id)
                verify(row.Accessible.expanded)
                keyClick(Qt.Key_Space)
                compare(page.sectionId, "")
            }
            compare(backend.changes, writes)
        }

        function test_directRoute() {
            const writes = backend.changes
            backend.readOnly = true
            page.parent.width = 360
            const oldHeight = page.parent.height
            try {
                page.parent.height = 340
                page.sectionId = "touchpad"
                const row = findChild(page, "keyboard-section-touchpad")
                tryCompare(row, "activeFocus", true)
                const speed = findChild(page, "keyboard-pointerSpeed")
                verify(waitForRendering(row))
                verify(speed && !speed.enabled && row.enabled)
                tryVerify(() => row.mapToItem(page, 0, 0).y >= 0 &&
                                speed.mapToItem(page, 0, speed.height).y <= page.height)
                mouseClick(row)
                compare(page.sectionId, "")
                compare(backend.changes, writes)
            } finally {
                page.parent.height = oldHeight
            }
        }

        function test_initialRoute() {
            const routed = createTemporaryObject(routedPage, page.parent, { sectionId: "pc" })
            verify(!!routed)
            const row = findChild(routed, "keyboard-section-pc")
            verify(waitForRendering(row))
            tryCompare(row, "activeFocus", true, 1000)
            tryVerify(() => row.mapToItem(routed, 0, 0).y >= 0 &&
                            row.mapToItem(routed, 0, row.height).y < routed.height, 1000)
        }

        function test_groups() {
            page.sectionId = "layout"
            const numbers = findChild(page, "keyboard-showNumbers")
            const home = findChild(page, "keyboard-showHomeEnd")
            verify(numbers && home && !home.enabled)
            numbers.toggle()
            tryCompare(home, "enabled", true)
            for (const width of [360, 768, 1100]) {
                page.parent.width = width
                for (const [section, key] of [["appearance", "keyOpacity"], ["static", "staticPercent"],
                                              ["touchpad", "touchpadWidth"], ["pc", "functionRow"]]) {
                    page.sectionId = section
                    tryVerify(() => !!findChild(page, "keyboard-" + key))
                    wait(10)
                    verify(!findChild(page, "keyboard-showNumbers"))
                    const control = findChild(page, "keyboard-" + key)
                    verify(control.width > 0 && control.width <= width)
                }
            }
            page.sectionId = "touchpad"
            const lock = findChild(page, "keyboard-dragLock")
            lock.toggle()
            tryCompare(lock, "checked", true)
            compare(backend.extra.dragLock, true)
            const pad = findChild(page, "keyboard-touchpadWidth")
            pad.forceActiveFocus()
            keyClick(Qt.Key_Right)
            tryCompare(pad, "value", 57)
            tryCompare(backend.extra, "touchpadWidth", 57)
            page.sectionId = "layout"
            backend.changes = 0
        }

        function test_keyboardOptions() {
            const initialWrites = backend.changes
            for (const [section, key, initial] of [
                ["layout", "slideToHide", true], ["appearance", "keyPreview", false],
                ["layout", "showAlternativeHints", false], ["languages", "showWordSuggestions", false],
                ["pc", "ansi", false], ["pc", "numberPad", false]
            ]) {
                page.sectionId = section
                const toggle = findChild(page, "keyboard-" + key)
                verify(!!toggle, key)
                compare(toggle.checked, initial)
                const writes = backend.changes
                toggle.toggle()
                compare(backend.extra[key], !initial)
                page.sectionId = "static"
                page.sectionId = section
                compare(findChild(page, "keyboard-" + key).checked, !initial)
                compare(backend.changes, writes + 1)
            }
            page.sectionId = "static"
            const share = findChild(page, "keyboard-staticPercent")
            compare(share.from, 40)
            compare(share.to, 70)
            share.forceActiveFocus()
            keyClick(Qt.Key_Right)
            tryCompare(share, "value", 70)
            tryCompare(backend.extra, "staticPercent", 70)
            page.sectionId = "layout"
            page.sectionId = "static"
            compare(findChild(page, "keyboard-staticPercent").value, 70)
            compare(backend.changes, initialWrites + 7)
            page.sectionId = "layout"
            backend.changes = 0
        }

        function test_toggleAndPointerEachSaveOnce() {
            page.sectionId = "layout"
            tryCompare(findChild(page, "keyboard-section-layout"), "activeFocus", true)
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

            verify(waitForRendering(toggle))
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
