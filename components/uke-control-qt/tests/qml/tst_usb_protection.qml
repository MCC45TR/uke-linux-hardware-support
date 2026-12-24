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
            property int calls: 0
            function loadUsbProtection() {}
            function setUsbProtection(locked, chargeOnly) {
                ++calls
                usbProtection = {known: true, busy: false, locked, chargeOnly, error: ""}
            }
        }
    }
    Uke.UsbRoleView { id: view; width: parent.width; topicPage: root }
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
