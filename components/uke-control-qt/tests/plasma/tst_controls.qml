// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import "../../src/plasma-applet/contents/ui" as Widget

Item {
    width: 480
    height: 910
    QtObject {
        id: backend
        signal changed()
        property var cast: ({scanning:false, sharing:false, receivers:[], status:""})
        property var options: ({})
        property var sessionState: ({})
        property bool sessionBusy: false
        property bool locked: false
        function setNight(on) { calls.push("night " + on) }
        function setSerial(on) { calls.push("serial " + on) }
        function setLocked(on) { calls.push("lock " + on) }
        function setWet(on) { calls.push("wet " + on) }
        function setSleep(on) { calls.push("sleep " + on) }
        function setBrightnessProfile(mode) { calls.push("profile " + mode); displayBusy = true }
        function setWarmth(amount) { calls.push("warmth " + amount); applying = true }
        function setStrength(index) { calls.push("strength " + index); applying = true }
        function setVrrPolicy(policy) { calls.push("vrr " + policy) }
        function setFloor(hz) { calls.push("floor " + hz) }
        function searchDisplays() { calls.push("search") }
        function connectDisplay(path, mode, file) { calls.push(path + " " + mode) }
        function setNightTarget(value) { calls.push("target " + value) }
        function requestKeyboard() { calls.push("keyboard") }
        property bool displayBusy: false
        property bool torchBusy: false
        property bool applying: false
        property bool failed: false
        property bool usbBlocked: false
        property var panel: ({})
        property var torch: ({})
        property string chargeMode: ""
        property var charge: ({})
        property int usb: 1
        property var usbSession: null
        property QtObject mockUsbSession: QtObject {
            property bool busy: false
            property string error: ""
            property var state: ({mode:"charge",attached:true,permitted:true,profile:{lock:"continue"}})
            function refresh() {}
            function request(args) {}
        }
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
        height: 890
        control: backend
    }
    TestCase {
        name: "PlasmaControls"
        when: windowShown
        function item(name) { return findChild(panel, name) }
        function init() {
            backend.usbSession = null
            panel.width = 400
            panel.height = 890
            backend.panel = {vrrPolicy: "never", rotation: false, rotation_policy: "inTabletMode", tablet_rotation_supported: true, automatic_brightness: true, trueTone: true, strength: 100}
            backend.torch = {available: true, on: false, step: 50, level: 50}
            backend.charge = {admitted:true, start:70, stop:90}
            backend.displayBusy = backend.torchBusy = backend.failed = backend.applying = backend.keyboard = backend.usbBlocked = false
            backend.usb = 1
            backend.cast = {scanning:false, sharing:false, receivers:[], status:""}
            backend.options = {wet:false, sleep:true, floor:30, maximum:119}
            backend.sessionState = {owned:false, ready:true, serial:false, night:false}
            backend.sessionBusy = backend.locked = false
            backend.pen = -2
            backend.calls = []
            waitForRendering(panel)
        }
        function test_chargeMode() {
            panel.width = 320
            const label = item("chargeMode")
            const fallback = label.text
            verify(fallback.length > 0)
            const labels = new Set()
            for (const mode of ["fast", "turbo", "standard", "trickle", "charging", "full", "discharging", "not-charging"]) {
                backend.chargeMode = mode
                verify(label.text.length > 0 && label.text !== fallback)
                labels.add(label.text)
            }
            compare(labels.size, 8)
            backend.chargeMode = "45W"
            compare(label.text, fallback)
            backend.chargeMode = ""
            compare(label.text, fallback)
            compare(backend.calls.length, 0)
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
                if (level > 0) verify(item("torchReading").text.startsWith((level / slider.stepSize) + " / " + (100 / slider.stepSize) + " · "))
            }
        }
        function test_twentyTorchSteps() {
            panel.width = 320
            const slider = item("torch")
            backend.torch = {available:true, on:false, step:5, level:10}
            tryCompare(slider, "stepSize", 5)
            for (let level = 5; level <= 100; level += 5) {
                const x = slider.leftPadding + slider.handle.width / 2 + (slider.availableWidth - slider.handle.width) * level / 100
                mousePress(slider, x, slider.height / 2)
                compare(backend.calls.length, 0)
                mouseRelease(slider, x, slider.height / 2)
                tryVerify(() => backend.calls.length === 1)
                compare(backend.calls.pop(), "torch " + level)
                backend.torch = {available:true, on:level !== 0, step:5, level:level || 100}
                backend.applying = false
                compare(slider.value, level)
                if (level > 0) verify(item("torchReading").text.startsWith((level / slider.stepSize) + " / " + (100 / slider.stepSize) + " · "))
            }
        }
        function test_rotationLayout() {
            const toggle = item("rotation")
            const tablet = item("tablet")
            for (const w of [270, 400]) {
                panel.width = w
                waitForRendering(panel)
                const tabletEdge = tablet.mapToItem(panel, tablet.width, 0).x
                const switchLeft = toggle.indicator.mapToItem(panel, 0, 0).x
                verify(tabletEdge <= switchLeft)
                const other = item("automatic").indicator
                compare(switchLeft, other.mapToItem(panel, 0, 0).x)
            }
            mouseClick(toggle.indicator)
            compare(backend.calls.join(), "desktop.rotation off")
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
            backend.pen = 255
            verify(!item("penLevel").visible)
            backend.keyboard = false
            backend.pen = -2
            verify(!item("keyboard").visible && !item("pen").visible)
        }
        function test_externalTorch() {
            const slider = item("torch")
            for (const value of [5, 100, 0, 10]) {
                backend.torch = {available:true, on:value > 0, level:value || 10, step:5}
                compare(slider.value, value)
            }
            backend.torch = {}
            verify(!slider.enabled)
            const unavailable = item("torchReading").text
            backend.torchBusy = true
            verify(item("torchReading").text !== unavailable)
            backend.torchBusy = false
            backend.torch = {available:true, on:false, level:50, step:50}
            compare(slider.value, 0)
            verify(item("torchReading").text !== unavailable)
            const off = item("torchReading").text
            backend.torch = {available:true, on:true, level:0, step:50}
            verify(item("torchReading").text !== off)
            compare(backend.calls.length, 0)
        }
        function test_alarmStates() {
            panel.width = 280
            const status = item("targetStatus")
            backend.sessionState = {night:true, wake:"alarm", alarmStatus:"ready"}
            const empty = status.text
            backend.sessionState = {night:true, wake:"alarm", alarmStatus:"reading", alarm:"09:44"}
            const reading = status.text
            verify(reading.length > 0 && reading !== empty && !reading.includes("09:44"))
            backend.sessionState = {night:true, wake:"alarm", alarmStatus:"failed"}
            verify(status.text !== reading && status.text !== empty)
            backend.sessionState = {night:true, wake:"alarm", alarmStatus:"ready", alarm:"06:15"}
            verify(status.text.includes("06:15"))
            backend.sessionBusy = true
            verify(!status.text.includes("06:15"))
            backend.sessionState = {night:true, wake:"learn"}
            backend.sessionBusy = false
            verify(!status.text.includes("06:15"))
            compare(backend.calls.length, 0)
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
        function test_extraSwitches() {
            mouseClick(item("wet"))
            mouseClick(item("night"))
            mouseClick(item("sleep"))
            mouseClick(item("usbLock"))
            mouseClick(item("serial"))
            compare(backend.calls.join(","), "wet true,night true,sleep false,lock true,serial true")
            backend.usb = 0
            verify(!item("usbLock").enabled && !item("serial").enabled)
            backend.sessionState = {owned:true, ready:false, serial:true, night:true}
            verify(item("serial").enabled && item("serial").checked)
            mouseClick(item("serial"))
            compare(backend.calls.pop(), "serial false")
            backend.sessionState = {owned:false, ready:false}
            backend.options = {}
            backend.usb = 1
            for (const name of ["serial", "wet", "night", "sleep"]) verify(!item(name).enabled)
        }
        function test_brightnessProfile() {
            const slider = item("brightnessProfile")
            backend.panel = {automatic_brightness:false, profileAvailable:true}
            verify(!slider.visible)
            backend.panel = {automatic_brightness:true, profileAvailable:true, brightnessProfile:""}
            verify(slider.visible && slider.enabled)
            verify(!item("profileHint").visible)
            compare(slider.value, 1)
            compare(backend.calls.length, 0)
            for (const mode of ["normal", "dim", "bright", "normal"]) {
                const index = ["dim", "normal", "bright"].indexOf(mode)
                mousePress(slider, 2, slider.height / 2)
                mouseMove(slider, slider.width - 2, slider.height / 2)
                compare(backend.calls.length, 0)
                mouseRelease(slider, 2 + (slider.width - 4) * index / 2, slider.height / 2)
                tryVerify(() => backend.displayBusy)
                compare(backend.calls.pop(), "profile " + mode)
                backend.panel = {automatic_brightness:true, profileAvailable:true, profilePending:false, brightnessProfile:mode}
                backend.displayBusy = false
                compare(slider.value, index)
            }
            slider.forceActiveFocus()
            keyClick(Qt.Key_Left)
            tryVerify(() => backend.displayBusy)
            compare(backend.calls.pop(), "profile dim")
            backend.failed = true
            backend.displayBusy = false
            compare(slider.value, 1)
            backend.panel = {automatic_brightness:true, profileAvailable:false, profilePending:true}
            verify(!slider.enabled && item("profileHint").visible)
            backend.panel = {}
            verify(!slider.visible)
        }
        function test_latestBrightnessSelection() {
            failOnWarning(/Binding loop/)
            const slider = item("brightnessProfile")
            backend.panel = {automatic_brightness:true, profileAvailable:true, brightnessProfile:"normal"}
            slider.forceActiveFocus()
            keyClick(Qt.Key_Left)
            tryVerify(() => backend.displayBusy)
            keyClick(Qt.Key_Right)
            tryCompare(slider, "value", 1)
            wait(0)
            keyClick(Qt.Key_Right)
            tryCompare(slider, "value", 2)
            wait(0)
            compare(backend.calls.join(), "profile dim")
            backend.panel = {automatic_brightness:true, profileAvailable:true, brightnessProfile:"dim"}
            backend.displayBusy = false
            tryCompare(backend.calls, "length", 2)
            compare(backend.calls.join(), "profile dim,profile bright")
            backend.panel = {automatic_brightness:true, profileAvailable:true, brightnessProfile:"bright"}
            backend.displayBusy = false
            compare(slider.value, 2)
        }
        function test_warmthSteps() {
            const slider = item("warmth")
            for (const limit of [100, 79]) {
                backend.panel = {warmth:7, warmthLimit:limit}
                compare(slider.value, 0)
                verify(item("resetWarmth").enabled)
                compare((slider.to - slider.from) / slider.stepSize, 4)
                for (const step of [-2, -1, 0, 1, 2]) {
                    const amount = Math.sign(step) * Math.round(Math.abs(step) * limit / 2)
                    const x = slider.handle.width / 2 + (slider.width - slider.handle.width) * (step + 2) / 4
                    mouseClick(slider, x, slider.height / 2)
                    tryVerify(() => backend.applying)
                    compare(backend.calls.pop(), "warmth " + amount)
                    backend.panel = {warmth:amount, warmthLimit:limit}
                    backend.applying = false
                    compare(slider.value, step * limit / 2)
                }
            }
        }
        function test_warmth() {
            backend.panel = {trueTone:true, strength:100, warmth:0, warmthLimit:80}
            backend.sessionState = {colorSensor:"invalid"}
            verify(!item("toneStatus") && !item("checkColor"))
            verify(item("strength").enabled)
            backend.panel = {trueTone:false, strength:100, warmth:0, warmthLimit:80}
            verify(!item("strength").enabled)
            const slider = item("warmth")
            verify(slider.enabled)
            compare(slider.from, -80)
            compare(slider.to, 80)
            mousePress(slider, slider.width - 2, slider.height / 2)
            compare(backend.calls.length, 0)
            mouseRelease(slider, slider.width - 2, slider.height / 2)
            tryCompare(backend.calls, "length", 1)
            compare(backend.calls.pop(), "warmth 80")
            backend.panel = {trueTone:false, strength:100, warmth:80, warmthLimit:80}
            backend.applying = false
            mouseClick(item("resetWarmth"))
            compare(backend.calls.pop(), "warmth 0")
            backend.applying = false
        }
        function test_strength() {
            const slider = item("strength")
            compare(slider.to - slider.from, 6)
            compare(slider.stepSize, 1)
            for (const i of [0, 1, 2, 3, 4, 5, 6]) {
                const x = slider.handle.width / 2 + (slider.width - slider.handle.width) * i / 6
                mousePress(slider, x, slider.height / 2)
                compare(backend.calls.length, 0)
                mouseRelease(slider, x, slider.height / 2)
                tryVerify(() => backend.calls.length === 1)
                compare(backend.calls.pop(), "strength " + i)
                backend.panel = {trueTone:true, strength:Math.round(i * 100 / 6)}
                backend.applying = false
            }
            backend.panel = {trueTone:false, strength:50}
            verify(!slider.enabled)
        }
        function test_vrrPopup() {
            const box = item("vrrPolicy")
            panel.width = 270
            waitForRendering(panel)
            mouseClick(box)
            tryVerify(() => box.popup.opened)
            tryVerify(() => box.popup.contentItem.itemAtIndex(1) !== null)
            const automatic = box.popup.contentItem.itemAtIndex(1)
            compare(automatic.text, box.textAt(1))
            mouseClick(automatic)
            tryVerify(() => !box.popup.visible)
            compare(backend.calls.join(","), "vrr automatic")
        }
        function test_vrrPolicy() {
            const box = item("vrrPolicy")
            backend.options = {} // A live floor is independent of adaptive sync.
            verify(item("noVrr").visible)
            verify(box.enabled)
            compare(box.currentValue, "never")
            box.forceActiveFocus()
            keyClick(Qt.Key_Down)
            compare(backend.calls.pop(), "vrr automatic")
            compare(box.currentValue, "never")
            backend.displayBusy = true
            verify(box.enabled)
            backend.panel = {vrrPolicy:"automatic"}
            backend.displayBusy = false
            compare(box.currentValue, "automatic")
            box.forceActiveFocus()
            keyClick(Qt.Key_Down)
            compare(backend.calls.pop(), "vrr always")
            backend.panel = {vrrPolicy:"always"}
            compare(box.currentValue, "always")
            keyClick(Qt.Key_Home)
            compare(backend.calls.pop(), "vrr never")
            backend.panel = {vrrPolicy:"always"}
            compare(box.currentValue, "always")
            backend.panel = {vrrPolicy:"unknown"}
            verify(!box.enabled)
            compare(box.currentIndex, -1)
            compare(backend.calls.length, 0)
        }
        function test_floor() {
            const box = item("floor")
            compare(box.currentValue, 30)
            compare(box.model.map(v => v.hz).join(","), "30,48,60,72,90,96,119")
            box.activated(1)
            compare(backend.calls.pop(), "floor 48")
            backend.options = {floor:31, maximum:59}
            compare(box.currentValue, 31)
            compare(box.model.map(v => v.hz).join(","), "30,31,48,59")
            backend.options = {}
            verify(!box.visible && item("noVrr").visible)
        }
        function test_finishTime() {
            backend.sessionState = {night:true, wake:"06:59", alarm:"08:05"}
            compare(item("hours").value, 6)
            compare(item("minutes").value, 59)
            item("minutes").increase()
            item("applyTime").click()
            compare(backend.calls.pop(), "target 360")
            item("alarm").click()
            compare(backend.calls.pop(), "target 1440")
            backend.sessionState = {night:true, wake:"alarm", alarm:"08:05"}
            verify(item("targetStatus").text.includes("08:05"))
            compare(item("hours").value, 8)
            compare(item("minutes").value, 5)
            backend.sessionState = {night:true, wake:"alarm", alarm:"00:15"}
            compare(item("hours").value, 0)
            compare(item("minutes").value, 15)
            backend.sessionState = {night:true, wake:"06:50", alarm:"08:05"}
            compare(item("hours").value, 6)
            compare(item("minutes").value, 50)
            item("learn").click()
            compare(backend.calls.pop(), "target 1441")
        }
        function test_usbTrustDoesNotResizePanel() {
            const model = backend.mockUsbSession
            const initial = model.state
            backend.usbSession = model
            panel.width = 320
            waitForRendering(panel)
            const serial = item("serial")
            const y = serial.y
            const adb = item("wiredAdb")
            verify(adb.visible)
            for (const state of [{mode:"adb",pending:"A".repeat(64)}, {mode:"adb",adb_authenticated:true}, {mode:"adb",adb_authenticated:true,adb_isolated:true}, {}, initial]) {
                model.state = state
                waitForRendering(panel)
                verify(adb.visible)
                compare(serial.y, y)
            }
        }
        function test_usbStatusStable() {
            backend.usbSession = backend.mockUsbSession
            waitForRendering(panel)
            const box = item("usbMode")
            const saved = panel.width
            const label = box.displayText
            const natural = box.implicitWidth
            const height = box.implicitHeight
            compare(height, panel.targetSize)
            for (const width of [315, 400, 355, 420]) {
                panel.width = width
                backend.usbSession.busy = true
                wait(2)
                compare(box.displayText, label)
                compare(box.implicitWidth, natural)
                compare(box.implicitHeight, height)
                backend.usbSession.busy = false
            }
            panel.width = saved
            verify(!panel.pending)
        }
        function test_pending() {
            backend.applying = true
            item("wet").click()
            verify(item("wet").checked)
            item("sleep").click()
            item("wet").click()
            item("wet").click()
            compare(backend.calls.length, 0)
            verify(item("automatic").enabled)
            backend.applying = false
            tryCompare(panel, "pending", false)
            compare(backend.calls.join(","), "sleep false,wet true")
            verify(!item("wet").checked)
        }
        function test_external() {
            verify(!item("staticKeyboard").visible)
            backend.panel = {external:true}
            verify(item("staticKeyboard").visible)
            backend.sessionState = {restartSession:true}
            verify(!item("staticKeyboard").enabled)
            backend.sessionState = {restartSession:false}
            verify(item("staticKeyboard").enabled)
            item("staticKeyboard").click()
            compare(backend.calls.pop(), "keyboard")
            backend.panel = {external:false}
            verify(!item("staticKeyboard").visible)
        }
        function test_miracast() {
            mouseClick(item("miracast"))
            compare(backend.calls.pop(), "search")
            backend.cast = {sharing:false, scanning:true, receivers:[{name:"TV", path:"sink"}], status:""}
            waitForRendering(panel)
            panel.contentItem.contentY = Math.max(0, panel.contentItem.contentHeight - panel.availableHeight)
            waitForRendering(panel)
            mouseClick(item("receiver"))
            compare(backend.calls.pop(), "sink mirror")
            mouseClick(item("extend"))
            panel.contentItem.contentY = Math.max(0, panel.contentItem.contentHeight - panel.availableHeight)
            waitForRendering(panel)
            mouseClick(item("receiver"))
            compare(backend.calls.pop(), "sink extend")
            item("media").click()
            verify(!item("extend").visible && item("windowMode").visible)
            item("windowMode").click()
            item("receiver").click()
            compare(backend.calls.pop(), "sink window")
            backend.cast = {sharing:true, scanning:false, receivers:[], status:"Sharing"}
            verify(!item("extend").visible)
            mouseClick(item("miracast"))
            compare(backend.calls.pop(), "search")
        }
        function test_unavailable() {
            panel.width = 270
            panel.height = 220
            backend.panel = backend.torch = backend.charge = {}
            backend.usb = -1
            waitForRendering(panel)
            for (const name of ["rotation", "automatic", "tone", "usb", "limits", "torch", "vrrPolicy"]) {
                verify(!item(name).enabled, name)
                verify(item(name).width <= panel.width, name)
            }
            verify(!item("apply").visible)
            compare(backend.calls.length, 0)
        }
    }
}
