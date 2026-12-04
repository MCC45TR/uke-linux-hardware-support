// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

SettingsSection {
    id: panel
    required property var settings
    readonly property var targets: settings.runtimePowerTargets()
    readonly property var sample: settings.runtimePower
    readonly property var sampledTarget: targets.find(target => target.device === sample.device)
    heading: i18n("Device runtime power")

    SettingsNote {
        visible: panel.targets.length === 0
        text: i18n("No supported devices expose runtime power information.")
    }
    Repeater {
        model: panel.targets
        delegate: FormCard.FormButtonDelegate {
            required property var modelData
            required property int index
            objectName: "runtimePowerSample" + index
            text: i18n("Sample %1", modelData.title)
            enabled: !panel.sample.busy
            onClicked: panel.settings.sampleRuntimePower(modelData.device)
        }
    }
    SafeText {
        visible: !!panel.sampledTarget
        text: panel.sampledTarget ? i18n("Sampled device") : ""
        description: panel.sampledTarget ? panel.sampledTarget.title : ""
    }
    Controls.BusyIndicator {
        Layout.alignment: Qt.AlignHCenter
        running: !!panel.sample.busy
        visible: running
    }
    Kirigami.InlineMessage {
        Layout.fillWidth: true
        type: Kirigami.MessageType.Warning
        text: panel.sample.message || ""
        visible: text.length > 0
    }
    Repeater {
        model: panel.sample.rows || []
        delegate: SafeText {
            required property var modelData
            text: modelData.title
            description: modelData.value
        }
    }
}
