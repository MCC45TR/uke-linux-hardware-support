// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Settings

Item {
    width: 480
    height: 420
    function i18n(text, ...args) {
        return args.reduce((result, value) => result.arg(value), text)
    }
    QtObject {
        id: backend
        property bool readOnly: false
        property bool simulation: false
        property bool busy: false
        property var flashlight: ({available: true, pending: false, on: false, step: 5, level: 5})
        property var calls: []
        function setFlashlightBrightness(value) {
            calls.push(value)
            flashlight = Object.assign({}, flashlight, {on: true, level: value})
        }
        function setFlashlight(on) { flashlight = Object.assign({}, flashlight, {on: on}) }
    }
    Settings.FlashlightPanel {
        id: panel
        width: 320
        settings: backend
    }
    TestCase {
        name: "FlashlightLevels"
        when: windowShown
        function item(name) { return findChild(panel, "flashlight" + name) }
        function init() {
            backend.readOnly = false
            backend.calls = []
            backend.flashlight = {available: true, pending: false, on: false, step: 5, level: 5}
            waitForRendering(panel)
        }
        function test_steps_data() {
            return [{tag: "legacy", step: 50, width: 480}, {tag: "twenty", step: 5, width: 320}]
        }
        function test_steps(data) {
            panel.width = data.width
            backend.flashlight = Object.assign({}, backend.flashlight, {step: data.step, level: data.step})
            const lower = item("Lower")
            const higher = item("Higher")
            const slider = item("Level")
            verify(!lower.enabled)
            compare(slider.stepSize, data.step)
            verify(slider.width > 0)
            for (let value = data.step; value <= 100; value += data.step) {
                if (value > data.step) {
                    mouseClick(higher)
                    compare(backend.calls.pop(), value)
                }
                compare(slider.value, value)
                compare(item("Reading").text, (value / data.step) + " / " + (100 / data.step) + " · " + value + "%")
            }
            verify(!higher.enabled)
            lower.forceActiveFocus()
            keyClick(Qt.Key_Space)
            compare(backend.calls.pop(), 100 - data.step)
            compare(backend.calls.length, 0)
        }
        function test_disabled() {
            for (const change of [{pending: true}, {available: false}, {step: 10}]) {
                backend.flashlight = Object.assign({available: true, pending: false, on: true, step: 5, level: 50}, change)
                for (const name of ["Level", "Lower", "Higher"]) verify(!item(name).enabled)
            }
            compare(backend.calls.length, 0)
        }
    }
}
