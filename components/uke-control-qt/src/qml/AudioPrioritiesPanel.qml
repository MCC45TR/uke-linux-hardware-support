// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

SettingsSection {
    id: panel
    required property var policy
    required property var devices
    required property bool captureMode
    required property bool readOnly
    readonly property var state: policy.state
    readonly property bool editable: state.known === true && !readOnly && !state.busy
    readonly property var order: captureMode ? capture : playback
    readonly property var candidates: (devices || []).filter(device => !order.includes(device.name))
    property var playback: []
    property var capture: []
    property int playbackDelay: 0
    property int captureDelay: 0
    property bool waitForIdle: false
    property bool modified: false
    heading: i18n("Audio priorities")

    function reloadDraft() {
        if (state.busy)
            return
        playback = Array.from(state.playback || [])
        capture = Array.from(state.capture || [])
        playbackDelay = state.playbackDelay || 0
        captureDelay = state.captureDelay || 0
        waitForIdle = state.waitForIdle === true
        waitToggle.checked = waitForIdle
        refreshDelay()
        modified = false
    }

    function refreshDelay() {
        if (returnDelay)
            returnDelay.value = captureMode ? captureDelay : playbackDelay
    }
    onCaptureModeChanged: refreshDelay()

    function setOrder(list) {
        if (captureMode)
            capture = list
        else
            playback = list
        modified = true
    }

    function move(from, to) {
        if (from < 0 || to < 0 || from >= order.length || to >= order.length)
            return
        const next = order.slice()
        next.splice(to, 0, next.splice(from, 1)[0])
        setOrder(next)
    }

    Component.onCompleted: {
        reloadDraft()
        policy.reload()
    }
    Connections {
        target: panel.policy
        function onChanged() { panel.reloadDraft() }
    }

    SettingsNote {
        visible: panel.state.known === true
        text: i18n("Devices are tried from top to bottom. Manual audio selections take priority. Changes apply the next time you sign in.")
    }
    SettingsNote {
        visible: panel.state.known === true && panel.order.length === 0
        text: panel.captureMode ? i18n("No microphone priority set") : i18n("No audio output priority set")
    }
    Repeater {
        model: panel.order
        delegate: FormCard.FormTextDelegate {
            id: row
            required property string modelData
            required property int index
            readonly property var device: panel.devices.find(device => device.name === modelData)
            text: device ? device.label : modelData
            description: !device || !device.available ? i18n("Disconnected") : ""
            trailing: RowLayout {
                Controls.ToolButton {
                    objectName: "raiseAudioPriority-" + row.index
                    icon.name: "go-up"
                    Accessible.name: i18n("Move %1 up", row.text)
                    enabled: panel.editable && row.index > 0
                    onClicked: panel.move(row.index, row.index - 1)
                }
                Controls.ToolButton {
                    objectName: "lowerAudioPriority-" + row.index
                    icon.name: "go-down"
                    Accessible.name: i18n("Move %1 down", row.text)
                    enabled: panel.editable && row.index + 1 < panel.order.length
                    onClicked: panel.move(row.index, row.index + 1)
                }
                Controls.ToolButton {
                    objectName: "removeAudioPriority-" + row.index
                    icon.name: "list-remove"
                    Accessible.name: i18n("Remove %1 from priority list", row.text)
                    enabled: panel.editable
                    onClicked: panel.setOrder(panel.order.filter((name, index) => index !== row.index))
                }
            }
        }
    }
    FormCard.FormComboBoxDelegate {
        id: available
        objectName: "addAudioPriority"
        visible: panel.state.known === true
        text: panel.captureMode ? i18n("Add a microphone") : i18n("Add an audio output")
        model: [{name: "", label: i18n("Choose a device")}].concat(panel.candidates)
        textRole: "label"
        currentIndex: 0
        enabled: panel.editable && panel.candidates.length > 0 && panel.order.length < 32
        displayMode: width < Kirigami.Units.gridUnit * 30
            ? FormCard.FormComboBoxDelegate.Dialog : FormCard.FormComboBoxDelegate.ComboBox
        onActivated: index => {
            const item = model[index]
            if (item && item.name)
                panel.setOrder(panel.order.concat(item.name))
            currentIndex = 0
        }
    }
    FormCard.FormSpinBoxDelegate {
        id: returnDelay
        objectName: "audioReturnDelay"
        label: i18n("Delay before returning (ms)")
        description: i18n("Wait for a preferred device to reconnect. Set to zero to return immediately.")
        from: 0
        to: 5000
        stepSize: 100
        visible: panel.state.known === true
        enabled: panel.editable
        onValueModified: {
            if (panel.captureMode)
                panel.captureDelay = value
            else
                panel.playbackDelay = value
            panel.modified = true
        }
    }
    FormCard.FormSwitchDelegate {
        id: waitToggle
        objectName: "waitForIdleAudioPriority"
        text: i18n("Wait for active recordings to finish")
        description: i18n("Keep the working microphone until recording stops when the preferred microphone returns.")
        visible: panel.state.known === true && panel.captureMode
        enabled: panel.editable
        onCheckedChanged: {
            if (!panel.editable || checked === panel.waitForIdle)
                return
            panel.waitForIdle = checked
            panel.modified = true
        }
    }
    FormCard.FormButtonDelegate {
        objectName: "saveAudioPriorities"
        visible: panel.state.known === true
        text: i18n("Save audio priorities")
        icon.name: "document-save"
        enabled: panel.editable && panel.modified
        onClicked: panel.policy.save(panel.playback, panel.capture, panel.playbackDelay,
                                     panel.captureDelay, panel.waitForIdle, panel.state.revision)
    }
    SettingsNote {
        objectName: "audioPriorityStatus"
        visible: text.length > 0
        text: panel.state.busy ? i18n("Checking or saving audio priorities…") : panel.state.message || ""
    }
}
