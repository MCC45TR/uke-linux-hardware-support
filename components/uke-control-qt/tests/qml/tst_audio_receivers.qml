// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Uke

TestCase {
    name: "AudioReceivers"
    when: windowShown
    visible: true
    width: 640
    height: 760

    function i18n(text) { return text }
    function i18nc(context, text, first, second) { return text.replace("%1", first).replace("%2", second) }

    QtObject {
        id: audioModel
        property var state: ({})
        property int currentMode: 0
        property int refreshes: 0
        function setActive(active) {}
        function setMode(mode) { currentMode = mode }
        function refresh() { refreshes++ }
    }
    Uke.AudioOutputsPanel {
        id: panel
        outputs: audioModel
        readOnly: true
        width: parent.width
    }

    function test_receiverSectionFollowsOutputState() {
        const capabilities = findChild(panel, "audioReceiverCapabilities")
        const tabs = findChild(panel, "audioDirection")
        const refresh = findChild(panel, "audioOutputRefresh")
        verify(!capabilities.visible)
        const receiver = {key: "eld-1", title: "DisplayPort audio capabilities",
                          rows: [{title: "LPCM", value: "2 channels · 48000 Hz"}]}
        audioModel.state = {known: true, receivers: [receiver]}
        verify(capabilities.visible)
        compare(capabilities.sections[0].rows[0].value, receiver.rows[0].value)
        tabs.currentIndex = 1
        compare(audioModel.currentMode, 1)
        verify(!capabilities.visible)
        tabs.currentIndex = 0
        verify(capabilities.visible)
        refresh.clicked()
        compare(audioModel.refreshes, 1)
        audioModel.state = {busy: true, receivers: [receiver]}
        verify(!capabilities.visible)
        audioModel.state = {known: true, receivers: []}
        verify(!capabilities.visible)
    }
}
