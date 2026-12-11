// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Uke

TestCase {
    name: "AudioPriorities"
    when: windowShown
    width: 420
    height: 850
    visible: true

    function i18n(message, value) { return value === undefined ? message : message.replace("%1", value) }

    QtObject {
        id: policy
        property var state: ({known: true, revision: "base", playback: ["external", "speaker"],
                              capture: ["mic_usb"], playbackDelay: 0, captureDelay: 100, waitForIdle: false})
        property var request: null
        signal changed()
        function reload() {}
        function save(playback, capture, playbackDelay, captureDelay, waitForIdle, revision) {
            request = {playback, capture, playbackDelay, captureDelay, waitForIdle, revision}
        }
    }

    Uke.AudioPrioritiesPanel {
        id: panel
        width: parent.width
        policy: policy
        captureMode: false
        readOnly: false
        devices: captureMode
            ? [{name: "mic_builtin", label: "Built-in microphone", available: true}]
            : [{name: "speaker", label: "Speakers", available: true}, {name: "dp", label: "DisplayPort", available: false}]
    }

    function test_preferenceEditingAndSave() {
        const add = findChild(panel, "addAudioPriority")
        const delay = findChild(panel, "audioReturnDelay")
        const save = findChild(panel, "saveAudioPriorities")
        const waitForIdle = findChild(panel, "waitForIdleAudioPriority")
        verify(!waitForIdle.visible)
        verify(!save.enabled)
        compare(panel.order, ["external", "speaker"])
        findChild(panel, "raiseAudioPriority-1").clicked()
        compare(panel.order, ["speaker", "external"])
        add.activated(1)
        compare(panel.order, ["speaker", "external", "dp"])
        findChild(panel, "removeAudioPriority-1").clicked()
        compare(panel.order, ["speaker", "dp"])
        delay.value = 1200
        delay.valueModified()

        panel.captureMode = true
        compare(panel.order, ["mic_usb"])
        compare(delay.value, 100)
        add.activated(1)
        compare(panel.order, ["mic_usb", "mic_builtin"])
        verify(waitForIdle.visible)
        waitForIdle.checked = true
        verify(panel.waitForIdle)
        verify(save.enabled)
        save.clicked()
        compare(policy.request, {playback: ["speaker", "dp"], capture: ["mic_usb", "mic_builtin"],
                                  playbackDelay: 1200, captureDelay: 100, waitForIdle: true, revision: "base"})
        panel.readOnly = true
        verify(!save.enabled && !add.enabled)
        panel.readOnly = false
        policy.state = {message: "External configuration"}
        policy.changed()
        verify(!add.enabled && !save.enabled)
        compare(findChild(panel, "audioPriorityStatus").textFormat, Text.PlainText)
    }
}
