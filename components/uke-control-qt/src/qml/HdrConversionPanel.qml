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
    readonly property var conversion: settings.hdrConversion
    readonly property bool ready: conversion.available && !readOnly && !conversion.busy
    readonly property string extension: formatIndex === 1 ? "webm" : "mkv"
    property int formatIndex: 0
    property url sourceFile

    SettingsNote {
        text: panel.conversion.available
            ? i18n("Convert a local 10-bit PQ or HLG video to BT.709 SDR.")
            : i18n("Install Fedora’s ffmpeg-free package to convert video.")
    }
    FileDialog {
        id: sourcePicker
        objectName: "hdrSourcePicker"
        title: i18n("Choose an HDR video")
        nameFilters: [i18n("Videos (*.mkv *.webm *.mp4 *.mov *.MKV *.WEBM *.MP4 *.MOV)")]
        onAccepted: panel.sourceFile = selectedFile
    }
    FileDialog {
        id: destinationPicker
        objectName: "hdrDestinationPicker"
        title: i18n("Save SDR video")
        fileMode: FileDialog.SaveFile
        options: FileDialog.DontConfirmOverwrite
        defaultSuffix: panel.extension
        nameFilters: panel.extension === "mkv" ? [i18n("Matroska (*.mkv)")] : [i18n("WebM (*.webm)")]
        onAccepted: {
            if (panel.ready)
                panel.settings.convertHdrVideo(panel.sourceFile, selectedFile, panel.extension,
                                               panel.formatIndex === 2 ? bitrate.value : 0)
        }
    }
    FormCard.FormButtonDelegate {
        objectName: "chooseHdrSource"
        text: i18n("Choose an HDR video")
        description: panel.settings.localPath(panel.sourceFile).split("/").pop()
        icon.name: "document-open"
        enabled: panel.ready
        onClicked: sourcePicker.open()
    }
    FormCard.FormComboBoxDelegate {
        objectName: "hdrOutputFormat"
        text: i18n("Output format")
        model: [i18n("MKV (VP9)"), i18n("WebM (VP9)"), i18n("MKV (Iris H.264)")]
        currentIndex: panel.formatIndex
        displayMode: width < Kirigami.Units.gridUnit * 30
            ? FormCard.FormComboBoxDelegate.Dialog : FormCard.FormComboBoxDelegate.ComboBox
        enabled: panel.ready
        onActivated: index => panel.formatIndex = index
    }
    FormCard.FormSpinBoxDelegate {
        id: bitrate
        objectName: "hdrIrisBitrate"
        label: i18n("Video bitrate (kbit/s)")
        from: 1
        to: 2147483
        value: 6000
        stepSize: 500
        visible: panel.formatIndex === 2
        enabled: panel.ready
    }
    FormCard.FormButtonDelegate {
        objectName: "saveSdrVideo"
        text: i18n("Save SDR video")
        icon.name: "document-save-as"
        enabled: panel.ready && panel.settings.localPath(panel.sourceFile).length > 0
        onClicked: destinationPicker.open()
    }
    FormCard.FormButtonDelegate {
        objectName: "cancelHdrConversion"
        text: i18n("Cancel conversion")
        icon.name: "process-stop"
        visible: panel.conversion.busy && !panel.readOnly
        enabled: !panel.conversion.stopping
        onClicked: panel.conversion.cancel()
    }
    Controls.BusyIndicator {
        Layout.alignment: Qt.AlignHCenter
        Accessible.name: i18n("HDR conversion in progress")
        running: panel.conversion.busy
        visible: running
    }
    SettingsNote {
        objectName: "hdrConversionStatus"
        text: panel.conversion.status
        visible: text.length > 0
    }
}
