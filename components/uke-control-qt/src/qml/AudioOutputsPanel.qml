// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

SettingsSection {
    id: panel
    required property var outputs
    property var priorities
    required property bool readOnly
    readonly property var state: outputs.state
    readonly property bool inputMode: direction.currentIndex === 1
    readonly property bool recordingMode: direction.currentIndex === 3
    readonly property bool streamMode: direction.currentIndex === 2 || panel.recordingMode
    readonly property var availableOutputs: (state.outputs || []).filter(output => output.available)
    heading: i18n("Audio devices")

    Component.onCompleted: {
        outputs.setMode(direction.currentIndex)
        outputs.setActive(true)
    }
    Component.onDestruction: if (outputs) outputs.setActive(false)

    Controls.TabBar {
        id: direction
        objectName: "audioDirection"
        Layout.fillWidth: true
        onCurrentIndexChanged: if (panel.outputs) panel.outputs.setMode(direction.currentIndex)
        Controls.TabButton {
            objectName: "audioOutputTab"
            text: i18n("Audio output")
            Accessible.onPressAction: direction.currentIndex = Controls.TabBar.index
        }
        Controls.TabButton {
            objectName: "audioInputTab"
            text: i18n("Microphones")
            Accessible.onPressAction: direction.currentIndex = Controls.TabBar.index
        }
        Controls.TabButton {
            objectName: "audioPlaybackTab"
            text: i18n("Playback")
            Accessible.onPressAction: direction.currentIndex = Controls.TabBar.index
        }
        Controls.TabButton {
            objectName: "audioRecordingTab"
            text: i18n("Recording")
            Accessible.onPressAction: direction.currentIndex = Controls.TabBar.index
        }
    }

    Kirigami.InlineMessage {
        Layout.fillWidth: true
        type: Kirigami.MessageType.Warning
        text: panel.state.message || ""
        visible: text.length > 0
    }
    SettingsNote {
        text: panel.state.busy ? i18n("Checking audio devices…")
            : panel.recordingMode ? i18n("No active recording streams")
            : panel.streamMode ? i18n("No active playback streams")
            : panel.inputMode ? i18n("No microphones available") : i18n("No audio outputs available")
        visible: !!panel.state.busy || (panel.state.known === true && (panel.streamMode
            ? !(panel.state.streams || []).length : !(panel.state.outputs || []).length))
    }
    Repeater {
        model: panel.streamMode ? [] : panel.state.outputs || []
        delegate: FormCard.FormButtonDelegate {
            id: row
            required property var modelData
            objectName: "audioOutput-" + row.modelData.index
            icon.name: panel.inputMode ? "audio-input-microphone" : "audio-speakers"
            text: row.modelData.label
            description: !row.modelData.available ? i18n("Disconnected")
                : row.modelData.current ? (panel.inputMode ? i18n("Current microphone") : i18n("Current output")) : ""
            enabled: !panel.readOnly && !panel.state.busy && row.modelData.available && !row.modelData.current
            onClicked: panel.outputs.choose(row.modelData.name, row.modelData.index)
        }
    }
    Repeater {
        model: panel.streamMode ? panel.state.streams || [] : []
        delegate: FormCard.FormComboBoxDelegate {
            id: stream
            required property var modelData
            objectName: (panel.recordingMode ? "audioRecordingInput-" : "audioPlaybackOutput-") + stream.modelData.index
            text: stream.modelData.label
            description: stream.modelData.detail || ""
            model: panel.availableOutputs
            textRole: "label"
            currentIndex: panel.availableOutputs.findIndex(output => output.index === stream.modelData.device)
            enabled: !panel.readOnly && !panel.state.busy && panel.availableOutputs.length > 0
            onActivated: index => {
                const output = panel.availableOutputs[index]
                if (output)
                    panel.outputs.moveStream(stream.modelData.index, stream.modelData.serial,
                                             output.name, output.index)
            }
        }
    }
    FormCard.FormButtonDelegate {
        objectName: "audioOutputRefresh"
        text: panel.recordingMode ? i18n("Refresh recording streams")
            : panel.streamMode ? i18n("Refresh playback streams")
            : panel.inputMode ? i18n("Refresh microphones") : i18n("Refresh audio outputs")
        enabled: !panel.state.busy
        onClicked: panel.outputs.refresh()
    }
    Loader {
        Layout.fillWidth: true
        active: panel.priorities !== undefined && panel.priorities !== null
        visible: active && !panel.streamMode
        sourceComponent: Component {
            AudioPrioritiesPanel {
                policy: panel.priorities
                devices: panel.state.outputs || []
                captureMode: panel.inputMode
                readOnly: panel.readOnly
            }
        }
    }
    InformationGrid {
        objectName: "audioReceiverCapabilities"
        Layout.fillWidth: true
        sections: !panel.inputMode && !panel.streamMode && !panel.state.busy
            ? panel.state.receivers || [] : []
    }
}
