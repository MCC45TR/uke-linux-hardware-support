// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Uke

TestCase {
    id: root
    name: "UsbProtection"
    when: windowShown
    width: 550
    height: 900
    visible: true
    function i18n(text) { return text }
    property var themeIcons: ({names: {}})
    property QtObject backend: QtObject {
        property bool readOnly: false
        property QtObject settings: QtObject {
            property bool busy: false
            property var usbPolicy: ({known: false, message: ""})
            property var usbProtection: ({known: true, busy: false, locked: false, chargeOnly: false, error: ""})
            property QtObject usbSession: QtObject {
                property var state: ({mode:"mtp", attached:true, permitted:true, profile:{share:"USB"}})
                property bool busy: false
                property string error: ""
                property var last: []
                function request(args) { last = args }
                function refresh() {}
            }
            property int calls: 0
            function loadUsbProtection() {}
            function setUsbProtection(locked, chargeOnly) {
                ++calls
                usbProtection = {known: true, busy: false, locked, chargeOnly, error: ""}
            }
        }
    }
    Uke.UsbRoleView { id: view; width: parent.width; topicPage: root }
    function test_adbBoundary() {
        const s = backend.settings.usbSession
        const saved = s.state
        const control = findChild(view, "usbDebug")
        for (const value of [undefined, false, true, "true"]) {
            s.state = {mode:"adb", attached:true, permitted:true, adb_isolated:value}
            compare(control.description.includes("/sdcard"), value === true)
            compare(control.description.includes("access your account"), value !== true)
        }
        s.state = saved
    }
    function test_continueAndAuto() {
        backend.readOnly = false
        const s = backend.settings.usbSession
        s.state = {mode:"charge", attached:false, permitted:true, profile:{automatic:"charge"}}
        const keep = findChild(view, "usbContinue")
        const auto = findChild(view, "usbAutomaticProfile")
        verify(keep.checked && keep.enabled && auto.enabled)
        keep.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Space)
        compare(s.last, ["lock","pause"])
        s.state = {mode:"mtp", attached:true, permitted:true, profile:{lock:"pause",automatic:"mtp"}}
        verify(!keep.checked)
        compare(auto.currentIndex,1)
        auto.activated(4)
        compare(s.last, ["auto","mtp+adb"])
        auto.activated(0)
        compare(s.last, ["auto","charge"])
        s.busy=true
        verify(!auto.enabled && !keep.enabled)
        s.busy=false
        s.state={mode:"mtp",attached:true,permitted:true,profile:{share:"USB"}}
    }
    function test_usbSession() {
        backend.readOnly = false
        const session = backend.settings.usbSession
        const mode = findChild(view, "usbMode")
        const adb = findChild(view, "usbDebug")
        verify(mode.enabled && adb.enabled)
        mode.activated(4)
        compare(session.last, ["mode","mtp+adb"])
        session.state = {mode:"mtp+adb",attached:true,permitted:true}
        verify(adb.checked)
        session.busy = true
        verify(!mode.enabled && !adb.enabled)
        session.busy = false
        session.state = {mode:"charge",attached:false,permitted:true}
        verify(!mode.enabled && !adb.enabled)
        view.lockedOnly = true
        verify(!mode.visible && !adb.visible)
        view.lockedOnly = false
    }
    function test_homeAndSpeed() {
        backend.readOnly = false
        const s = backend.settings.usbSession
        const home = findChild(view, "usbHome")
        const folder = findChild(view, "usbFolder")
        const speed = findChild(view, "usbSpeed")
        s.state = {mode:"charge", attached:true, permitted:true, profile:{share:"~"}}
        verify(home.enabled && home.checked && !folder.visible && !speed.visible)
        home.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Space)
        compare(s.last, ["share","USB"])
        s.state = {mode:"mtp", attached:true, permitted:true, profile:{share:"USB"}, speed:"high-speed"}
        verify(!home.enabled && !home.checked && folder.visible && !folder.enabled)
        verify(speed.visible)
        compare(speed.rate, "480 Mbit/s")
        s.state = {mode:"mtp+adb", attached:true, permitted:true, profile:{share:"~"}, speed:"super-speed"}
        compare(speed.rate, "5 Gbit/s")
        s.state = {mode:"mtp", attached:true, permitted:true, profile:{share:"~"}, speed:"super-speed-plus"}
        compare(speed.rate, "10 Gbit/s")
        s.state = {mode:"mtp", attached:true, permitted:true, profile:{share:"USB"}}
    }
    function test_modes() {
        const lock = findChild(view, "usbProtectLocked")
        const charge = findChild(view, "usbChargeOnly")
        const role = findChild(view, "usbRequestRole")
        verify(lock.enabled && charge.enabled)
        compare(backend.settings.calls, 0)
        verify(charge.visible && !lock.visible)
        view.lockedOnly = true
        verify(!charge.visible && lock.visible && !role.visible)
        compare(backend.settings.calls, 0)
        lock.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Space)
        verify(backend.settings.usbProtection.locked)
        view.lockedOnly = false
        charge.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Space)
        verify(backend.settings.usbProtection.chargeOnly)
        verify(!lock.enabled && !role.enabled)
        view.lockedOnly = true
        verify(!lock.enabled && lock.checked)
        view.lockedOnly = false
        charge.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Space)
        verify(lock.enabled && lock.checked && role.enabled)
        compare(backend.settings.calls, 3)
        backend.readOnly = true
        verify(!lock.enabled && !charge.enabled)
    }
}
