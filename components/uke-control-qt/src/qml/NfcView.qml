// SPDX-License-Identifier: MIT
pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

TileGrid {
    id: view
    readonly property var reader: backend.settings.nfc
    readonly property var reading: reader.report
    readonly property bool recordActionsAvailable: !backend.readOnly && !backend.simulation
    minimumTileWidth: Kirigami.Units.gridUnit * 24

    SettingsSection {
        heading: i18n("Read an NFC tag")
        Kirigami.Icon {
            Layout.alignment: Qt.AlignHCenter
            Layout.topMargin: Kirigami.Units.largeSpacing
            Layout.preferredWidth: Kirigami.Units.iconSizes.huge
            Layout.preferredHeight: Layout.preferredWidth
            source: "network-wireless"
            Accessible.ignored: true
        }
        SettingsNote {
            text: view.reading.message || i18n("Connect an external NFC reader and hold a tag near it.")
        }
        Controls.BusyIndicator {
            visible: running
            running: view.reading.busy || false
            Layout.alignment: Qt.AlignHCenter
        }
        FormCard.FormButtonDelegate {
            objectName: "nfcStart"
            text: i18n("Start reading")
            icon.name: "media-playback-start"
            enabled: !backend.simulation && !view.reading.busy && (view.reading.supported || false)
            onClicked: view.reader.start()
        }
        FormCard.FormButtonDelegate {
            objectName: "nfcInspect"
            text: i18n("Check reader")
            icon.name: "view-refresh"
            visible: !view.reading.supported
            enabled: !backend.simulation && !view.reading.busy
            onClicked: view.reader.inspect()
        }
        FormCard.FormButtonDelegate {
            text: i18n("Start NFC reader service")
            icon.name: "system-run"
            visible: !view.reading.supported && !backend.readOnly && !backend.simulation
            enabled: !view.reading.busy
            onClicked: view.reader.startService()
        }
        FormCard.FormButtonDelegate {
            text: i18n("Stop reading")
            icon.name: "media-playback-stop"
            visible: (view.reading.busy && !view.reading.startingService) || false
            onClicked: view.reader.stop()
        }
    }

    SettingsSection {
        heading: i18n("Tag contents")
        visible: (view.reading.records || []).length > 0
        SettingsNote {
            objectName: "nfcCopyReceipt"
            text: i18n("Copied to clipboard.")
            visible: view.reading.copied || false
        }
        Repeater {
            model: view.reading.records || []
            delegate: ColumnLayout {
                id: record
                required property int index
                required property var modelData
                Layout.fillWidth: true
                spacing: 0
                SafeText {
                    Layout.fillWidth: true
                    text: record.modelData.title
                    description: record.modelData.value
                    descriptionItem.wrapMode: Text.WrapAnywhere
                }
                FormCard.FormButtonDelegate {
                    objectName: "nfcCopyText"
                    Layout.fillWidth: true
                    text: i18n("Copy text")
                    icon.name: "edit-copy"
                    visible: view.recordActionsAvailable && !!record.modelData.canCopyText
                    enabled: !view.reading.busy
                    onClicked: view.reader.copyRecordText(record.index, record.modelData.value)
                }
                FormCard.FormButtonDelegate {
                    objectName: "nfcReviewWebLink"
                    Layout.fillWidth: true
                    text: i18n("Review web link")
                    icon.name: "internet-web-browser"
                    visible: view.recordActionsAvailable && !!record.modelData.webAddress
                    enabled: !view.reading.busy
                    onClicked: {
                        if (view.reader.reviewWebLink(record.index))
                            view.linkReview.open()
                    }
                }
            }
        }
        FormCard.FormButtonDelegate {
            text: i18n("Clear read content")
            icon.name: "edit-clear"
            onClicked: view.reader.clear()
        }
    }

    readonly property FormCard.FormCardDialog linkReview: FormCard.FormCardDialog {
        id: dialog
        objectName: "nfcWebLinkReview"
        parent: Controls.Overlay.overlay
        title: i18n("Review web address")
        width: Math.min(parent.width - Kirigami.Units.largeSpacing * 2, Kirigami.Units.gridUnit * 28)
        height: Math.min(implicitHeight, parent.height - Kirigami.Units.largeSpacing * 2)
        standardButtons: Controls.Dialog.Cancel
        onClosed: view.reader.cancelWebLink()

        SafeText {
            text: i18n("Address from the NFC tag")
            description: view.reading.webLinkToConfirm || ""
            descriptionItem.wrapMode: Text.WrapAnywhere
        }
        FormCard.FormButtonDelegate {
            objectName: "nfcCopyWebLink"
            text: i18n("Copy address")
            icon.name: "edit-copy"
            enabled: !!view.reading.webLinkToConfirm
            onClicked: view.reader.copyReviewedWebLink()
        }
        FormCard.FormButtonDelegate {
            objectName: "nfcOpenWebLink"
            text: i18n("Open in browser")
            icon.name: "internet-web-browser"
            enabled: !!view.reading.webLinkToConfirm
            onClicked: {
                view.reader.confirmWebLink()
                dialog.close()
            }
        }
    }
    onReadingChanged: {
        if (linkReview && linkReview.visible && !reading.webLinkToConfirm)
            linkReview.close()
    }
    onVisibleChanged: {
        if (linkReview && !visible)
            linkReview.close()
    }
}
