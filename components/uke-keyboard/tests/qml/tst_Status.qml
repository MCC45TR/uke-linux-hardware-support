import QtQuick
import QtTest
import "../../qml" as Uke

Item {
    id: host
    width: 810
    height: 500
    property bool statusAudio: false
    property bool statusBluetooth: false
    property bool statusWifi: false
    Uke.StatusGroup {
        id: group
        anchors.right: parent.right
        preferences: host
        surface: host
    }
    TestCase {
        name: "KeyboardStatus"
        when: windowShown
        function test_lazyPopup() {
            for (const name of ["Wifi", "Bluetooth", "Audio"]) {
                const id = "keyboard-status-" + name.toLowerCase()
                verify(!findChild(group, id))
                host["status" + name] = true
                tryVerify(() => !!findChild(group, id))
                const button = findChild(group, id)
                tryVerify(() => button.width > 1)
                mouseClick(button)
                const popup = findChild(group, "keyboard-indicator-popup")
                tryCompare(popup, "opened", true)
                verify(popup.x >= 0 && popup.x + popup.width <= host.width)
                verify(popup.y >= 0 && popup.y + popup.height <= host.height)
                wait(100)
                popup.close()
                tryCompare(popup, "visible", false)
                host["status" + name] = false
                tryVerify(() => !findChild(group, id))
            }
        }
    }
}
