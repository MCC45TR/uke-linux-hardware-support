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
    readonly property var copyState: settings.storageCopy
    readonly property bool ready: !readOnly && !copyState.busy
    readonly property bool archiving: operation.currentIndex === 1
    heading: i18n("Background storage jobs")

    FileDialog {
        id: sourcePicker
        title: i18n("Choose the source file")
        onAccepted: source.text = panel.settings.localPath(selectedFile)
    }
    FolderDialog {
        id: folderPicker
        objectName: "storageCopyFolderPicker"
        title: i18n("Choose the source folder")
        onAccepted: source.text = panel.settings.localPath(selectedFolder)
    }
    FileDialog {
        id: destinationPicker
        objectName: "storageCopyDestinationPicker"
        title: panel.archiving ? i18n("Choose a new archive") : i18n("Choose a new destination")
        fileMode: FileDialog.SaveFile
        defaultSuffix: panel.archiving ? "tar" : ""
        onAccepted: destination.text = panel.settings.localPath(selectedFile)
    }
    FormCard.FormComboBoxDelegate {
        id: operation
        objectName: "storageCopyOperation"
        text: i18n("Operation")
        enabled: panel.ready
        model: [i18n("Copy file"), i18n("Archive folder")]
    }
    FormCard.FormTextFieldDelegate {
        id: source
        objectName: "storageCopySource"
        label: panel.archiving ? i18n("Source folder") : i18n("Source file")
        enabled: panel.ready
        trailing: Controls.ToolButton {
            icon.name: "document-open"
            Accessible.name: panel.archiving ? i18n("Browse for the source folder") : i18n("Browse for the source file")
            onClicked: panel.archiving ? folderPicker.open() : sourcePicker.open()
        }
    }
    FormCard.FormTextFieldDelegate {
        id: destination
        objectName: "storageCopyDestination"
        label: panel.archiving ? i18n("Destination archive") : i18n("Destination file")
        description: panel.archiving ? i18n("Choose a new tar filename in an existing folder.")
                                    : i18n("Choose a new filename in an existing folder.")
        enabled: panel.ready
        trailing: Controls.ToolButton {
            icon.name: "document-save-as"
            Accessible.name: i18n("Browse for the destination file")
            onClicked: destinationPicker.open()
        }
    }
    FormCard.FormComboBoxDelegate {
        id: limit
        objectName: "storageCopyLimit"
        text: i18n("Read and write limits")
        enabled: panel.ready
        model: [i18n("2 MB/s read, 1 MB/s write"), i18n("8 MB/s read, 4 MB/s write"),
                i18n("64 MB/s read, 32 MB/s write")]
        currentIndex: 1
    }
    FormCard.FormButtonDelegate {
        objectName: "startStorageCopy"
        text: panel.archiving ? i18n("Archive folder") : i18n("Copy file")
        icon.name: panel.archiving ? "package-x-generic" : "edit-copy"
        enabled: panel.ready && source.text.startsWith("/") && destination.text.startsWith("/")
        onClicked: {
            if (panel.archiving)
                panel.settings.startStorageArchive(source.text, destination.text, limit.currentIndex)
            else
                panel.settings.startStorageCopy(source.text, destination.text, limit.currentIndex)
        }
    }
    FormCard.FormButtonDelegate {
        objectName: "cancelStorageCopy"
        text: panel.archiving ? i18n("Cancel archive") : i18n("Cancel copy")
        icon.name: "process-stop"
        visible: panel.copyState.busy === true
        onClicked: panel.settings.cancelStorageCopy()
    }
    Controls.BusyIndicator {
        Layout.alignment: Qt.AlignHCenter
        Accessible.name: panel.archiving ? i18n("Archive in progress") : i18n("Copy in progress")
        running: panel.copyState.busy === true
        visible: running
    }
    SafeText {
        objectName: "storageCopyStatus"
        Layout.fillWidth: true
        text: panel.copyState.message || ""
        visible: text.length > 0
    }
}
