// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

SettingsSection {
    id: panel
    required property var settings
    required property bool readOnly
    readonly property var job: settings.cpuBoostShortcut
    readonly property bool editable: !readOnly && !job.busy
    property bool showResult: false
    heading: i18n("CPU boost at launch")

    SettingsNote {
        text: i18n("The shortcut applies a brief scheduling hint when the application starts. Close any running instance before using it.")
    }
    FileDialog {
        id: picker
        title: i18n("Choose an application executable")
        onAccepted: program.text = panel.settings.localPath(selectedFile)
    }
    FormCard.FormTextFieldDelegate {
        id: program
        objectName: "cpuBoostExecutable"
        label: i18n("Executable")
        enabled: panel.editable
        onTextChanged: panel.showResult = false
        trailing: Controls.ToolButton {
            icon.name: "document-open"
            Accessible.name: i18n("Browse for executable")
            onClicked: picker.open()
        }
    }
    FormCard.FormSpinBoxDelegate {
        id: minimum
        objectName: "cpuBoostMinimum"
        label: i18n("Minimum CPU hint (%)")
        from: 5
        to: 40
        value: 20
        enabled: panel.editable
        onValueChanged: panel.showResult = false
    }
    FormCard.FormSpinBoxDelegate {
        id: duration
        objectName: "cpuBoostDuration"
        label: i18n("CPU boost duration (ms)")
        from: 100
        to: 5000
        stepSize: 100
        value: 1500
        enabled: panel.editable
        onValueChanged: panel.showResult = false
    }
    FormCard.FormButtonDelegate {
        objectName: "createCpuBoostShortcut"
        text: i18n("Create CPU boost shortcut")
        icon.name: "list-add"
        enabled: panel.editable && program.text.startsWith("/")
        onClicked: {
            panel.showResult = true
            panel.settings.updateCpuBoostShortcut(program.text, minimum.value, duration.value, false)
        }
    }
    FormCard.FormButtonDelegate {
        objectName: "removeCpuBoostShortcut"
        text: i18n("Remove CPU boost shortcut")
        icon.name: "list-remove"
        enabled: panel.editable && program.text.startsWith("/")
        onClicked: {
            panel.showResult = true
            panel.settings.updateCpuBoostShortcut(program.text, minimum.value, duration.value, true)
        }
    }
    Kirigami.InlineMessage {
        Layout.fillWidth: true
        type: panel.job.done ? Kirigami.MessageType.Positive : Kirigami.MessageType.Warning
        text: panel.showResult ? panel.job.message || "" : ""
        visible: text.length > 0
    }
}
