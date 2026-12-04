// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

SettingsSection {
    id: panel
    required property var outputs
    required property bool readOnly
    readonly property var state: outputs.state
    readonly property bool inputMode: direction.currentIndex === 1
    heading: i18n("Audio devices")

    Component.onCompleted: {
        outputs.setInputMode(inputMode)
        outputs.setActive(true)
    }
    Component.onDestruction: if (outputs) outputs.setActive(false)

    Controls.TabBar {
        id: direction
        Layout.fillWidth: true
        onCurrentIndexChanged: if (panel.outputs) panel.outputs.setInputMode(direction.currentIndex === 1)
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
    }

    Kirigami.InlineMessage {
        Layout.fillWidth: true
        type: Kirigami.MessageType.Warning
        text: panel.state.message || ""
        visible: text.length > 0
    }
    SettingsNote {
        text: panel.state.busy ? i18n("Checking audio devices…")
            : panel.inputMode ? i18n("No microphones available") : i18n("No audio outputs available")
        visible: !!panel.state.busy || (panel.state.known === true && !(panel.state.outputs || []).length)
    }
    Repeater {
        model: panel.state.outputs || []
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
    FormCard.FormButtonDelegate {
        objectName: "audioOutputRefresh"
        text: panel.inputMode ? i18n("Refresh microphones") : i18n("Refresh audio outputs")
        enabled: !panel.state.busy
        onClicked: panel.outputs.refresh()
    }
}
