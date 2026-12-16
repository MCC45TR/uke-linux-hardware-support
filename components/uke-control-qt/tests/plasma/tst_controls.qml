// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import "../../src/plasma-applet/contents/ui" as Widget

Item {
    width: 480
    height: 560
    QtObject {
        id: backend
        property int percentage: 62
        property int batteryState: 1
        property int lid: 0
        property int brightness: 63
        property bool displayBusy: false
        property bool torchBusy: false
        property bool failed: false
        property var panel: ({})
        property var torch: ({})
        property var calls: []
        function open(topic) { calls.push("open " + topic); return true }
        function preference(key, value) { calls.push(key + " " + value) }
        function flashlight(level) { calls.push("torch " + level) }
        function setBrightness(level) { calls.push("brightness " + level) }
        function refresh() { calls.push("refresh") }
    }
    Widget.QuickPanel {
        id: panel
        width: 400
        height: 510
        control: backend
    }
    Component {
        id: secondPanel
        Widget.QuickPanel { width: 280; height: 360; control: backend }
    }
    TestCase {
        name: "PlasmaControls"
        when: windowShown
        function item(name) { return findChild(panel, name) }
        function init() {
            panel.width = 400
            panel.height = 510
            backend.panel = {rotation: false, rotation_policy: "inTabletMode", tablet_rotation_supported: true, automatic_brightness: true}
            backend.torch = {available: true, on: false, step: 50, level: 50}
            backend.displayBusy = backend.torchBusy = backend.failed = false
            backend.brightness = 63
            backend.calls = []
            waitForRendering(panel)
        }
        function test_tabletMode() {
            const selector = item("rotation")
            compare(selector.currentIndex, 1)
            compare(selector.count, 3)
            selector.activated(1)
            compare(backend.calls.length, 0)
            selector.activated(2)
            compare(backend.calls.pop(), "desktop.rotation off")
            backend.panel = {rotation: true, rotation_policy: "always", tablet_rotation_supported: true}
            compare(selector.currentIndex, 0)
            selector.activated(1)
            compare(backend.calls.pop(), "desktop.rotation tablet")
            backend.panel = {rotation: false}
            compare(selector.count, 2)
            compare(selector.currentIndex, 1)
            selector.activated(0)
            compare(backend.calls.pop(), "desktop.rotation on")
        }
        function test_actions() {
            mouseClick(item("automatic"))
            compare(backend.calls.pop(), "desktop.brightness off")
            mouseClick(item("charging"))
            compare(backend.calls.pop(), "open charging")
            mouseClick(item("refresh"))
            compare(backend.calls.pop(), "refresh")
            item("openControl").forceActiveFocus()
            keyClick(Qt.Key_Space)
            compare(backend.calls.pop(), "open ")
            const slider = item("brightness")
            slider.forceActiveFocus()
            keyClick(Qt.Key_Right)
            compare(backend.calls, ["brightness 64"])
        }
        function test_torch() {
            verify(!item("level100").visible)
            mouseClick(item("torch"))
            compare(backend.calls.pop(), "torch 1")
            backend.torch = {available: true, on: true, step: 50, level: 50}
            tryVerify(() => item("level100").visible)
            waitForRendering(panel)
            mouseClick(item("level100"))
            compare(backend.calls.pop(), "torch 100")
            backend.torchBusy = true
            verify(!item("torch").enabled)
            verify(!item("level50").enabled)
            verify(item("automatic").enabled)
        }
        function test_unavailable() {
            backend.panel = {rotation: false, rotation_policy: "unknown", tablet_rotation_supported: true}
            backend.torch = {}
            backend.brightness = -1
            backend.failed = true
            for (const name of ["automatic", "rotation", "brightness", "torch"])
                verify(!item(name).enabled, name)
            verify(item("error").visible)
            verify(item("refresh").enabled)
            compare(backend.calls.length, 0)
        }
        function test_resizeRotation() {
            failOnWarning(/Binding loop detected/)
            const other = createTemporaryObject(secondPanel, panel.parent)
            verify(other !== null)
            const selector = findChild(other, "rotation")
            const preferred = selector.implicitWidth
            for (const size of [420, 285, 395, 270]) {
                other.width = size
                waitForRendering(other)
                compare(selector.implicitWidth, preferred)
                compare(selector.currentIndex, 1)
                verify(selector.width > 0 && selector.width <= size)
            }
            compare(backend.calls.length, 0)
        }
        function test_narrow() {
            panel.width = 280
            panel.height = 270
            waitForRendering(panel)
            for (const name of ["charging", "more", "rotation", "brightness", "torch", "openControl"]) {
                const button = item(name)
                const point = button.mapToItem(panel, 0, 0)
                verify(point.x >= 0 && point.x + button.width <= panel.width + 1, name)
            }
            const footer = item("openControl")
            verify(footer.y + footer.height <= panel.height)
        }
    }
}
