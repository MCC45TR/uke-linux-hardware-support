// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import "../../src/plasma-applet/contents/ui" as Widget

Item {
    width: 480
    height: 560
    QtObject {
        id: backend
        signal changed()
        property bool displayBusy: false
        property bool torchBusy: false
        property bool applying: false
        property bool failed: false
        property bool usbBlocked: false
        property var panel: ({})
        property var torch: ({})
        property var charge: ({})
        property int usb: 1
        property int pen: -2
        property bool keyboard: false
        property var calls: []
        function preference(key, value) { calls.push(key + " " + value) }
        function flashlight(level) { calls.push("torch " + level); applying = true }
        function setCharge(start, stop) { calls.push("charge " + start + " " + stop) }
        function setTrueTone(on) { calls.push("tone " + on) }
        function setUsb(on) { calls.push("usb " + on) }
    }
    Widget.QuickPanel {
        id: panel
        width: 400
        height: 510
        control: backend
    }
    TestCase {
        name: "PlasmaControls"
        when: windowShown
        function item(name) { return findChild(panel, name) }
        function init() {
            panel.width = 400
            panel.height = 510
            backend.panel = {rotation: false, rotation_policy: "inTabletMode", tablet_rotation_supported: true, automatic_brightness: true, trueTone: true}
            backend.torch = {available: true, on: false, step: 50, level: 50}
            backend.charge = {admitted:true, start:70, stop:90}
            backend.displayBusy = backend.torchBusy = backend.failed = backend.applying = backend.keyboard = backend.usbBlocked = false
            backend.usb = 1
            backend.pen = -2
            backend.calls = []
            waitForRendering(panel)
        }
        function test_drag() {
            const range = item("limits")
            let thumb = range.first.handle
            mousePress(range, thumb.x + thumb.width / 2, range.height / 2)
            mouseMove(range, range.width * 0.25, range.height / 2)
            mouseRelease(range, range.width * 0.25, range.height / 2)
            verify(range.first.value < 70)
            compare(range.first.value, Math.round(range.first.value))
            verify(item("apply").visible)
            const slider = item("torch")
            mousePress(slider, 5, slider.height / 2)
            mouseMove(slider, slider.width / 2, slider.height / 2)
            mouseMove(slider, slider.width - 5, slider.height / 2)
            compare(backend.calls.length, 0)
            mouseRelease(slider, slider.width - 5, slider.height / 2)
            tryVerify(() => backend.calls.length === 1)
            compare(backend.calls.pop(), "torch 100")
        }
        function test_range() {
            const slider = item("limits")
            compare(slider.first.value, 70)
            compare(slider.second.value, 90)
            verify(!item("apply").visible)
            slider.first.handle.forceActiveFocus()
            keyClick(Qt.Key_Right)
            compare(slider.first.value, 71)
            slider.second.handle.forceActiveFocus()
            keyClick(Qt.Key_Left)
            compare(slider.second.value, 89)
            compare(backend.calls.length, 0)
            verify(item("apply").visible)
            mouseClick(item("apply"))
            compare(backend.calls.pop(), "charge 71 89")
            backend.charge = {admitted:true, start:71, stop:89}
            verify(!item("apply").visible)
        }
        function test_bounds() {
            const slider = item("limits")
            backend.charge = {admitted:true, start:94, stop:95}
            slider.first.handle.forceActiveFocus()
            keyClick(Qt.Key_Right)
            compare(slider.first.value, 94)
            slider.second.handle.forceActiveFocus()
            keyClick(Qt.Key_Left)
            compare(slider.second.value, 95)
            backend.charge = {admitted:true, start:50, stop:55}
            keyClick(Qt.Key_Left)
            compare(slider.second.value, 55)
            backend.charge = {admitted:true, start:95, stop:100}
            slider.first.handle.forceActiveFocus()
            keyClick(Qt.Key_Right)
            compare(slider.first.value, 95)
            compare(backend.calls.length, 0)
        }
        function test_torch() {
            const slider = item("torch")
            compare(slider.value, 0)
            for (const level of [50, 100, 0]) {
                const x = 2 + (slider.width - 4) * level / 100
                mousePress(slider, x, slider.height / 2)
                compare(backend.calls.length, 0)
                mouseRelease(slider, x, slider.height / 2)
                tryVerify(() => backend.calls.length === 1)
                compare(backend.calls.pop(), "torch " + level)
                backend.torch = {available:true, on:level !== 0, step:50, level:level || 100}
                backend.applying = false
                compare(slider.value, level)
            }
        }
        function test_rotation() {
            verify(item("rotation").checked)
            verify(item("tablet").checked)
            compare(item("tablet").text, "")
            mouseClick(item("tablet"))
            compare(backend.calls.pop(), "desktop.rotation on")
            backend.panel = {rotation:true, rotation_policy:"always", tablet_rotation_supported:true}
            mouseClick(item("tablet"))
            compare(backend.calls.pop(), "desktop.rotation tablet")
            backend.panel = {rotation:false, rotation_policy:"inTabletMode", tablet_rotation_supported:true}
            mouseClick(item("rotation"))
            compare(backend.calls.pop(), "desktop.rotation off")
            backend.panel = {rotation:false, rotation_policy:"never", tablet_rotation_supported:true}
            verify(!item("tablet").enabled)
            mouseClick(item("rotation"))
            compare(backend.calls.pop(), "desktop.rotation tablet")
            backend.panel = {rotation:true}
            verify(!item("tablet").visible)
            mouseClick(item("rotation"))
            compare(backend.calls.pop(), "desktop.rotation off")
        }
        function test_settings() {
            mouseClick(item("tone"))
            mouseClick(item("automatic"))
            mouseClick(item("usb"))
            compare(backend.calls.join(","), "tone false,desktop.brightness off,usb false")
            backend.usb = 0
            mouseClick(item("usb"))
            compare(backend.calls.pop(), "usb true")
            backend.usbBlocked = backend.failed = true
            verify(item("error").visible)
        }
        function test_accessories() {
            verify(!item("keyboard").visible && !item("pen").visible)
            backend.keyboard = true
            backend.pen = -1
            verify(item("keyboard").visible && item("pen").visible && !item("penLevel").visible)
            backend.pen = 0
            verify(item("penLevel").visible)
            backend.pen = 83
            verify(item("penLevel").text.includes("83"))
            backend.keyboard = false
            backend.pen = -2
            verify(!item("keyboard").visible && !item("pen").visible)
        }
        function test_rejected() {
            mouseClick(item("tablet"))
            backend.panel = Object.assign({}, backend.panel)
            verify(item("tablet").checked)
            mouseClick(item("rotation"))
            backend.panel = Object.assign({}, backend.panel)
            verify(item("rotation").checked)
            const slider = item("torch")
            mouseClick(slider, slider.width - 2, slider.height / 2)
            tryVerify(() => backend.applying)
            backend.applying = false
            backend.torch = Object.assign({}, backend.torch)
            compare(slider.value, 0)
            backend.charge = {start:70, stop:90, admitted:false}
            verify(!item("limits").enabled)
        }
        function test_unavailable() {
            panel.width = 270
            panel.height = 220
            backend.panel = backend.torch = backend.charge = {}
            backend.usb = -1
            waitForRendering(panel)
            for (const name of ["rotation", "automatic", "tone", "usb", "limits", "torch"]) {
                verify(!item(name).enabled, name)
                verify(item(name).width <= panel.width, name)
            }
            verify(!item("apply").visible)
            compare(backend.calls.length, 0)
        }
    }
}
