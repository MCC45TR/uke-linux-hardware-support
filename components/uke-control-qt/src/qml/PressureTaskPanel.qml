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
    readonly property bool available: task.available || task.ioBudgetAvailable
    readonly property bool diskMode: task.ioBudgetAvailable && (!task.available || diskBudget.checked)
    readonly property bool editable: available && !readOnly && !task.busy && !task.pickingWindow
    heading: i18n("Background command")

    SettingsNote {
        text: !panel.available
            ? i18n("The installed Uke Control package does not provide background command limits.")
            : panel.diskMode
            ? i18n("Limit reads and writes on the selected storage device. Closing Uke Control stops the command.")
            : i18n("Run a command that can slow down under memory or storage pressure. Closing Uke Control stops it.")
    }
    FormCard.FormSwitchDelegate {
        id: diskBudget
        objectName: "useStorageIoBudget"
        text: i18n("Limit disk I/O")
        visible: panel.task.available && panel.task.ioBudgetAvailable
        enabled: panel.editable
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
    FolderDialog {
        id: budgetFolder
        title: i18n("Choose a folder on the storage device to limit")
        onAccepted: budgetPath.text = panel.settings.localPath(selectedFolder)
    }
    FormCard.FormTextFieldDelegate {
        id: executable
        objectName: "psiExecutable"
        label: i18n("Executable")
        visible: panel.available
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
        visible: panel.available
        enabled: panel.editable
    }
    FormCard.FormTextFieldDelegate {
        id: directory
        objectName: "psiWorkingDirectory"
        label: i18n("Working directory")
        description: i18n("Defaults to your home folder.")
        visible: panel.available
        enabled: panel.editable
        trailing: Controls.ToolButton {
            icon.name: "folder-open"
            Accessible.name: i18n("Browse for a working directory")
            onClicked: folder.open()
        }
    }
    FormCard.FormTextFieldDelegate {
        id: budgetPath
        objectName: "storageTaskBudgetFolder"
        label: i18n("Folder on the storage device to limit")
        description: i18n("Leave blank to use the device that holds the working directory.")
        visible: panel.diskMode
        enabled: panel.editable
        trailing: Controls.ToolButton {
            icon.name: "folder-open"
            Accessible.name: i18n("Browse for a folder on the storage device")
            onClicked: budgetFolder.open()
        }
    }
    FormCard.FormComboBoxDelegate {
        id: limit
        objectName: "storageTaskIoLimit"
        text: i18n("Read and write limits")
        visible: panel.diskMode
        enabled: panel.editable
        model: [i18n("2 MB/s read, 1 MB/s write"), i18n("8 MB/s read, 4 MB/s write"),
                i18n("64 MB/s read, 32 MB/s write")]
        currentIndex: 1
    }
    FormCard.FormTextFieldDelegate {
        id: foregroundPid
        objectName: "psiForegroundPid"
        label: i18n("Foreground process ID")
        description: i18n("Choose a process in your desktop session or leave blank to watch system pressure.")
        validator: IntValidator { bottom: 1; top: 2147483647 }
        inputMethodHints: Qt.ImhDigitsOnly
        visible: panel.task.available && !panel.diskMode
        enabled: panel.editable
        onTextChanged: panel.task.forgetForegroundWindowUnless(text)
    }
    FormCard.FormButtonDelegate {
        objectName: "pickPressureForegroundWindow"
        text: i18n("Choose a foreground window")
        icon.name: "window"
        visible: foregroundPid.visible && panel.task.windowPickingAvailable && !panel.readOnly
        enabled: panel.editable
        onClicked: panel.settings.pickPressureForegroundWindow()
    }
    SettingsNote {
        objectName: "pressureWindowSelectionStatus"
        text: panel.task.windowSelectionStatus
        visible: foregroundPid.visible && text.length > 0
    }
    Connections {
        target: panel.task
        function onForegroundWindowPicked(pid) { foregroundPid.text = pid }
    }
    FormCard.FormSwitchDelegate {
        id: includeCpu
        objectName: "psiForegroundCpu"
        text: i18n("Include foreground CPU pressure")
        visible: foregroundPid.visible && foregroundPid.text.length > 0
        enabled: panel.editable && foregroundPid.acceptableInput
    }
    FormCard.FormButtonDelegate {
        objectName: "startPressureTask"
        text: i18n("Run background command")
        icon.name: "media-playback-start"
        visible: panel.available
        enabled: panel.editable && executable.text.startsWith("/")
            && (directory.text.length === 0 || directory.text.startsWith("/"))
            && (panel.diskMode ? budgetPath.text.length === 0 || budgetPath.text.startsWith("/")
                               : foregroundPid.text.length === 0 || foregroundPid.acceptableInput)
        onClicked: {
            if (panel.diskMode)
                panel.settings.startIoBudgetTask(executable.text, args.text, directory.text, budgetPath.text, limit.currentIndex)
            else
                panel.settings.startPressureTask(executable.text, args.text, directory.text,
                                                 foregroundPid.text, includeCpu.visible && includeCpu.checked)
        }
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
