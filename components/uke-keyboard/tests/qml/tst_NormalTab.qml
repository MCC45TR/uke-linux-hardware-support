import QtQuick
import QtQuick.VirtualKeyboard
import QtTest
import "../../qml" as Keyboard

Item {
    id: fixture
    width: 900
    height: 420
    TextInput { focus: true; width: parent.width; height: 30 }
    InputPanel {
        id: panel
        anchors.bottom: parent.bottom
        width: parent.width
    }
    QtObject {
        id: sink
        property var events: []
        function beginKey() {}
        function cancelKey() {}
        function beginShortcut() { return true }
        function cancelShortcut() {}
        function sendShortcut(code, text, control, alt) { events.push([code, text, control, alt]) }
        function navigateEditor(code, count) { events.push([code, count]) }
    }
    Keyboard.KeyboardExtras {
        id: extras
        keyboard: panel.keyboard
        nativePanel: sink
        normalMode: true
        showArrows: false
        showTab: false
        showModifiers: false
        showHints: false
        blurred: false
        keyOpacity: 1
        clipboardAvailable: false
        split: false
        emojiKey: false
        holdEnabled: false
        holdDelay: 600
    }

    TestCase {
        name: "NormalTab"
        when: windowShown
        function test_tab() {
            Qt.inputMethod.show()
            tryVerify(() => !!extras.spaceKey)
            const key = findChild(fixture, "normal-navigation-" + Qt.Key_Tab)
            verify(key !== null && !key.visible)
            extras.showTab = true
            tryVerify(() => key.visible && key.width > 0)
            verify(!key.autoRepeat)
            mouseClick(key)
            compare(sink.events, [[Qt.Key_Tab, 1]])
            extras.showModifiers = true
            extras.showArrows = true
            const ctrl = findChild(fixture, "normal-control-key")
            tryVerify(() => ctrl.visible && ctrl.width > 0)
            const alt = findChild(fixture, "normal-alt-key")
            const edge = button => button.mapToItem(fixture, 0, 0)
            tryVerify(() => Math.abs(edge(key).x - edge(extras.shiftKey).x) <= 1)
            tryVerify(() => Math.abs(edge(key).y + key.height - edge(extras.shiftKey).y) <= 1)
            tryVerify(() => Math.abs(edge(ctrl).x + ctrl.width - edge(alt).x) <= 1)
            tryVerify(() => Math.abs(edge(alt).x + alt.width - edge(extras.modifierAnchor).x) <= 1)
            mouseClick(ctrl)
            mouseClick(key)
            compare(sink.events[1], [Qt.Key_Tab, "", true, false])
            verify(!ctrl.checked)
            extras.normalMode = false
            tryCompare(key, "visible", false)
            extras.normalMode = true
            extras.showTab = false
            tryCompare(key, "visible", false)
            verify(ctrl.visible)
        }
    }
}
