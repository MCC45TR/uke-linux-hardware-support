// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Dialogs
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

SettingsSection {
    id: panel
    required property var settings
    required property bool readOnly
    readonly property var job: settings.fexShortcut
    readonly property bool editable: settings.fexAvailable && !readOnly && !job.busy
    property bool showResult: false

    SettingsNote {
        visible: !panel.settings.fexAvailable
        text: i18n("Install Fedora FEX and its x86-64 root filesystem to create launchers.")
    }
    FileDialog {
        id: applicationPicker
        title: i18n("Choose a shared application file")
        onAccepted: application.text = panel.settings.localPath(selectedFile)
    }
    FolderDialog {
        id: directoryPicker
        title: i18n("Choose a working directory")
        onAccepted: directory.text = panel.settings.localPath(selectedFolder)
    }
    FormCard.FormTextFieldDelegate {
        id: titleField
        objectName: "fexLauncherName"
        label: i18n("Launcher name")
        enabled: panel.editable
        onTextChanged: panel.showResult = false
    }
    FormCard.FormTextFieldDelegate {
        id: application
        objectName: "fexApplicationPath"
        label: i18n("Application path")
        description: i18n("Enter an absolute path in the FEX guest or choose a shared file.")
        enabled: panel.editable
        onTextChanged: panel.showResult = false
        trailing: Controls.ToolButton {
            icon.name: "document-open"
            Accessible.name: i18n("Browse for a shared application file")
            onClicked: applicationPicker.open()
        }
    }
    FormCard.FormComboBoxDelegate {
        id: graphics
        objectName: "fexGraphicsMode"
        text: i18n("Graphics mode")
        model: panel.settings.fexVulkanAvailable ? [i18n("Use FEX settings"), i18n("Vulkan in the guest (Turnip)")]
                                                  : [i18n("Use FEX settings")]
        currentIndex: 0
        enabled: panel.editable && model.length > 1
        displayMode: width < Kirigami.Units.gridUnit * 30
            ? FormCard.FormComboBoxDelegate.Dialog : FormCard.FormComboBoxDelegate.ComboBox
        onCurrentIndexChanged: panel.showResult = false
    }
    FormCard.FormTextAreaDelegate {
        id: argumentsField
        objectName: "fexApplicationArguments"
        label: i18n("Arguments")
        description: i18n("Optional. Enter one argument per line.")
        enabled: panel.editable
        onTextChanged: panel.showResult = false
    }
    FormCard.FormTextFieldDelegate {
        id: directory
        objectName: "fexWorkingDirectory"
        label: i18n("Working directory")
        description: i18n("Optional. Choose a local folder for relative paths.")
        enabled: panel.editable
        onTextChanged: panel.showResult = false
        trailing: Controls.ToolButton {
            icon.name: "folder-open"
            Accessible.name: i18n("Browse for a working directory")
            onClicked: directoryPicker.open()
        }
    }
    FormCard.FormSwitchDelegate {
        id: terminal
        objectName: "fexTerminal"
        text: i18n("Open in a terminal")
        enabled: panel.editable
        onCheckedChanged: panel.showResult = false
    }
    FormCard.FormButtonDelegate {
        objectName: "createFexLauncher"
        text: i18n("Create application launcher")
        icon.name: "list-add"
        enabled: panel.editable && titleField.text.trim().length > 0 && application.text.startsWith("/")
                 && (directory.text.length === 0 || directory.text.startsWith("/"))
        onClicked: {
            panel.showResult = true
            panel.settings.addFexShortcut(titleField.text, application.text, argumentsField.text, directory.text,
                                         panel.settings.fexVulkanAvailable && graphics.currentIndex === 1,
                                         terminal.checked)
        }
    }
    SettingsNote {
        objectName: "fexLauncherResult"
        text: panel.showResult ? panel.job.message || "" : ""
        visible: text.length > 0
    }
}
