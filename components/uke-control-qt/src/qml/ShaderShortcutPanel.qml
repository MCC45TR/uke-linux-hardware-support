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
    readonly property var job: settings.shaderShortcut
    readonly property var retention: settings.shaderRetention ?? ({})
    readonly property bool currentRetention: retention.profile === profile.text && retention.keep === retain.value
    readonly property bool editable: !readOnly && !job.busy
    property bool showResult: false
    heading: i18n("Mesa shader cache")

    FileDialog {
        id: picker
        title: i18n("Choose an application executable")
        onAccepted: program.text = panel.settings.localPath(selectedFile)
    }
    FormCard.FormTextFieldDelegate {
        id: program
        objectName: "shaderExecutable"
        label: i18n("Executable")
        enabled: panel.editable
        onTextChanged: panel.showResult = false
        trailing: Controls.ToolButton {
            icon.name: "document-open"
            Accessible.name: i18n("Browse for executable")
            onClicked: picker.open()
        }
    }
    FormCard.FormTextFieldDelegate {
        id: profile
        objectName: "shaderProfile"
        label: i18n("Profile name")
        placeholderText: i18n("Letters, numbers, dots, underscores or hyphens")
        validator: RegularExpressionValidator { regularExpression: /^[A-Za-z0-9][A-Za-z0-9._-]{0,126}$/ }
        enabled: panel.editable
        onTextChanged: panel.showResult = false
    }
    FormCard.FormSpinBoxDelegate {
        id: size
        objectName: "shaderBudget"
        label: i18n("Cache size (MiB)")
        from: 1
        to: 1024
        value: 128
        enabled: panel.editable
        onValueChanged: panel.showResult = false
    }
    FormCard.FormSwitchDelegate {
        id: versioned
        objectName: "shaderAutomatic"
        text: i18n("Separate cache for each Mesa version")
        checked: true
        enabled: panel.editable
        onCheckedChanged: panel.showResult = false
    }
    FormCard.FormButtonDelegate {
        objectName: "createShaderShortcut"
        text: i18n("Create shortcut")
        icon.name: "list-add"
        enabled: panel.editable && program.text.startsWith("/") && profile.text.length > 0
        onClicked: {
            panel.showResult = true
            panel.settings.createShaderShortcut(program.text, profile.text, size.value, versioned.checked)
        }
    }
    Kirigami.InlineMessage {
        Layout.fillWidth: true
        type: panel.job.saved ? Kirigami.MessageType.Positive : Kirigami.MessageType.Warning
        text: panel.showResult ? panel.job.message || "" : ""
        visible: text.length > 0
    }

    FormCard.FormSpinBoxDelegate {
        id: retain
        objectName: "shaderRetentionCount"
        label: i18n("Previous Mesa cache generations to keep")
        from: 0
        to: 99
        value: 2
        enabled: !panel.readOnly && !panel.retention.busy
    }
    FormCard.FormButtonDelegate {
        objectName: "shaderRetentionPreview"
        text: i18n("Preview old cache cleanup")
        enabled: !panel.readOnly && !panel.retention.busy && profile.text.length > 0
        onClicked: panel.settings.requestShaderRetention(profile.text, retain.value, false)
    }
    SettingsNote {
        objectName: "shaderRetentionResult"
        visible: text.length > 0
        text: panel.currentRetention ? (panel.retention.message || "") : ""
    }
    FormCard.FormButtonDelegate {
        objectName: "shaderRetentionReview"
        text: i18n("Clear old cache generations")
        visible: panel.currentRetention && panel.retention.canApply === true
        enabled: !panel.readOnly && !panel.retention.busy
        onClicked: {
            confirm.profile = profile.text
            confirm.keep = retain.value
            confirm.open()
        }
    }

    readonly property FormCard.FormCardDialog confirmation: FormCard.FormCardDialog {
        id: confirm
        objectName: "shaderRetentionDialog"
        property string profile: ""
        property int keep: 0
        parent: Controls.Overlay.overlay
        title: i18n("Clear old cache generations")
        standardButtons: Controls.Dialog.Cancel
        width: Math.min(parent.width - Kirigami.Units.largeSpacing * 2, Kirigami.Units.gridUnit * 28)
        height: Math.min(implicitHeight, parent.height - Kirigami.Units.largeSpacing * 2)
        SettingsNote {
            text: i18n("Apply the preview to %1. The current Mesa cache and caches in use are kept.", confirm.profile)
        }
        FormCard.FormButtonDelegate {
            objectName: "shaderRetentionConfirm"
            text: i18n("Clear old caches")
            enabled: !panel.readOnly && panel.currentRetention && panel.retention.canApply === true
                && confirm.profile === profile.text && confirm.keep === retain.value
            onClicked: {
                panel.settings.requestShaderRetention(confirm.profile, confirm.keep, true)
                confirm.close()
            }
        }
    }
}
