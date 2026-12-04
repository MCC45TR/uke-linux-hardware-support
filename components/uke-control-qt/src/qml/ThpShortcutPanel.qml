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
    readonly property var job: settings.thpShortcut
    readonly property bool editable: !readOnly && !job.busy
    property bool showResult: false
    heading: i18n("Large memory pages")

    SettingsNote {
        text: i18n("The shortcut sets the policy for a fresh application process and its children. Close any running instance before using it. Requested pages still depend on the system's memory policy.")
    }
    FileDialog {
        id: picker
        title: i18n("Choose an application executable")
        onAccepted: program.text = panel.settings.localPath(selectedFile)
    }
    FormCard.FormTextFieldDelegate {
        id: program
        objectName: "thpExecutable"
        label: i18n("Executable")
        enabled: panel.editable
        onTextChanged: panel.showResult = false
        trailing: Controls.ToolButton {
            icon.name: "document-open"
            Accessible.name: i18n("Browse for executable")
            onClicked: picker.open()
        }
    }
    FormCard.FormComboBoxDelegate {
        id: mode
        objectName: "thpMode"
        text: i18n("Transparent huge pages")
        textRole: "label"
        model: [{label: i18n("Only where the application requests them"), value: "advised"},
                {label: i18n("Disabled for this application"), value: "off"}]
        currentIndex: 0
        enabled: panel.editable
        onCurrentIndexChanged: panel.showResult = false
    }
    FormCard.FormButtonDelegate {
        objectName: "createThpShortcut"
        text: i18n("Create large-page shortcut")
        icon.name: "list-add"
        enabled: panel.editable && program.text.startsWith("/")
        onClicked: {
            panel.showResult = true
            panel.settings.updateThpShortcut(program.text, mode.model[mode.currentIndex].value, false)
        }
    }
    FormCard.FormButtonDelegate {
        objectName: "removeThpShortcut"
        text: i18n("Remove large-page shortcut")
        icon.name: "list-remove"
        enabled: panel.editable && program.text.startsWith("/")
        onClicked: {
            panel.showResult = true
            panel.settings.updateThpShortcut(program.text, mode.model[mode.currentIndex].value, true)
        }
    }
    Kirigami.InlineMessage {
        Layout.fillWidth: true
        type: panel.job.done ? Kirigami.MessageType.Positive : Kirigami.MessageType.Warning
        text: panel.showResult ? panel.job.message || "" : ""
        visible: text.length > 0
    }
}
