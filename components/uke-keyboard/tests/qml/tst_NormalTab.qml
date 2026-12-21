import QtQuick
import QtQuick.VirtualKeyboard
import QtTest
import "../../qml" as Keyboard

Item {
    id: fixture
    width: 900
    height: 420
    QtObject {
        id: preferencesModel
        property bool staticMode: false
        property bool floatingOpen: false
        property bool showIndicators: false
        property var actionDeck: null
        property int refreshMask: 15
        property int panelRate: 60
        function chooseRate(hz) { panelRate = hz }
        property int staticLetterSize: 0
        property int dockPercent: 30
        property int staticPercent: 55
        property int panelLight: 65
        property bool lightFailure: false
        property bool staticAutomatic: false
        property int requested: -1
        function adjustLight(value) { requested = value; staticAutomatic = value === 0 }
        property bool showTab: false
        property bool showWordSuggestions: false
        property bool showNumbers: false
        property int backgroundOpacity: 70
        property int keyOpacity: 20
    }
    Keyboard.KeyboardSettingsPopup {
        id: settings
        parent: fixture
        preferences: preferencesModel
        onChanged: (name, value) => preferencesModel[name] = value
    }
    SignalSpy {
        id: changes
        target: settings
        signalName: "changed"
    }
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
        function test_popup() {
            settings.open()
            tryCompare(settings, "opened", true)
            const toggle = findChild(settings.contentItem, "keyboard-setting-showTab")
            verify(toggle !== null && !toggle.checked)
            compare(changes.count, 0)
            toggle.toggle()
            compare(preferencesModel.showTab, true)
            compare(changes.count, 1)
            preferencesModel.showTab = false
            tryCompare(toggle, "checked", false)
            compare(changes.count, 1)
            const suggestions = findChild(settings.contentItem, "keyboard-setting-showWordSuggestions")
            verify(suggestions !== null && !suggestions.checked)
            suggestions.toggle()
            compare(preferencesModel.showWordSuggestions, true)
            compare(changes.count, 2)
            settings.close()
            tryCompare(settings, "visible", false)
        }
        function test_static_controls() {
            preferencesModel.staticMode = true
            settings.open()
            tryCompare(settings, "opened", true)
            const auto = findChild(settings.contentItem, "static-automatic-brightness")
            const brightness = findChild(settings.contentItem, "static-brightness")
            const size = findChild(settings.contentItem, "keyboard-height")
            const fonts = findChild(settings.contentItem, "static-label-size")
            compare([size.from, size.to, size.value], [40, 70, 55])
            compare([brightness.from, brightness.to, brightness.value], [1, 100, 65])
            const refresh = findChild(settings.contentItem, "static-refresh")
            compare(refresh.count, 4)
            compare(refresh.currentIndex, 2)
            refresh.activated(1)
            compare(preferencesModel.panelRate, 48)
            preferencesModel.refreshMask = 5
            compare(refresh.count, 2)
            compare(refresh.currentIndex, -1)
            refresh.activated(1)
            compare(preferencesModel.panelRate, 60)
            preferencesModel.refreshMask = 0
            verify(!refresh.enabled)
            preferencesModel.refreshMask = 15
            compare(fonts.count, 3)
            compare(fonts.currentIndex, 0)
            verify(auto.visible && auto.enabled)
            mouseClick(auto)
            compare(preferencesModel.requested, 0)
            mouseClick(auto)
            compare(preferencesModel.requested, 65)
            preferencesModel.staticMode = false
            tryVerify(() => !brightness.visible && !auto.visible)
            compare(size.value, 30)
            settings.close()
            tryCompare(settings, "visible", false)
        }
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
