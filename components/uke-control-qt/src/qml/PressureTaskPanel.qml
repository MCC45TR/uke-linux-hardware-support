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
    readonly property var task: settings.pressureTask
    readonly property bool editable: task.available && !readOnly && !task.busy
    heading: i18n("Pressure-aware background command")

    SettingsNote {
        text: panel.task.available
            ? i18n("Run a command that can slow down under memory or storage pressure. Closing Uke Control stops it.")
            : i18n("The installed Uke Control package does not provide the pressure monitor.")
    }
    FileDialog {
        id: picker
        title: i18n("Choose a background executable")
        onAccepted: executable.text = panel.settings.localPath(selectedFile)
    }
    FolderDialog {
        id: folder
        title: i18n("Choose a working directory")
        onAccepted: directory.text = panel.settings.localPath(selectedFolder)
    }
    FormCard.FormTextFieldDelegate {
        id: executable
        objectName: "psiExecutable"
        label: i18n("Executable")
        visible: panel.task.available
        enabled: panel.editable
        trailing: Controls.ToolButton {
            icon.name: "document-open"
            Accessible.name: i18n("Browse for an executable")
            onClicked: picker.open()
        }
    }
    FormCard.FormTextAreaDelegate {
        id: args
        objectName: "psiArguments"
        label: i18n("Arguments")
        description: i18n("Optional. Enter one argument per line.")
        visible: panel.task.available
        enabled: panel.editable
    }
    FormCard.FormTextFieldDelegate {
        id: directory
        objectName: "psiWorkingDirectory"
        label: i18n("Working directory")
        description: i18n("Defaults to your home folder.")
        visible: panel.task.available
        enabled: panel.editable
        trailing: Controls.ToolButton {
            icon.name: "folder-open"
            Accessible.name: i18n("Browse for a working directory")
            onClicked: folder.open()
        }
    }
    FormCard.FormTextFieldDelegate {
        id: foregroundPid
        objectName: "psiForegroundPid"
        label: i18n("Foreground process ID")
        description: i18n("Choose a process in your desktop session or leave blank to watch system pressure.")
        validator: IntValidator { bottom: 1; top: 2147483647 }
        inputMethodHints: Qt.ImhDigitsOnly
        visible: panel.task.available
        enabled: panel.editable
    }
    FormCard.FormSwitchDelegate {
        id: includeCpu
        objectName: "psiForegroundCpu"
        text: i18n("Include foreground CPU pressure")
        visible: panel.task.available && foregroundPid.text.length > 0
        enabled: panel.editable && foregroundPid.acceptableInput
    }
    FormCard.FormButtonDelegate {
        objectName: "startPressureTask"
        text: i18n("Run background command")
        icon.name: "media-playback-start"
        visible: panel.task.available
        enabled: panel.editable && executable.text.startsWith("/")
            && (directory.text.length === 0 || directory.text.startsWith("/"))
            && (foregroundPid.text.length === 0 || foregroundPid.acceptableInput)
        onClicked: panel.settings.startPressureTask(executable.text, args.text, directory.text,
                                                   foregroundPid.text, includeCpu.visible && includeCpu.checked)
    }
    FormCard.FormButtonDelegate {
        objectName: "stopPressureTask"
        text: i18n("Stop background command")
        icon.name: "process-stop"
        visible: panel.task.busy && !panel.readOnly
        enabled: !panel.task.stopping
        onClicked: panel.task.cancel()
    }
    SettingsNote {
        objectName: "pressureTaskStatus"
        text: panel.task.status
        visible: text.length > 0
    }
    SettingsNote {
        objectName: "pressureTaskDetails"
        text: panel.task.details
        visible: text.length > 0
        maximumLineCount: 24
    }
}
