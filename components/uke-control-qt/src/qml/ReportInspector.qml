// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

ColumnLayout {
    id: panel
    required property var settings
    readonly property var report: settings.localReport
    property bool showResult: false
    property string copyStatus: ""
    onShowResultChanged: copyStatus = ""
    onReportChanged: copyStatus = ""

    component ReportFolderField: FormCard.FormTextFieldDelegate {
        id: field
        enabled: !panel.report.busy
        onTextChanged: panel.showResult = false
        trailing: Controls.ToolButton {
            icon.name: "document-open-folder"
            Accessible.name: i18n("Browse for %1", field.label)
            onClicked: {
                folderPicker.field = field
                folderPicker.open()
            }
        }
    }
    FolderDialog {
        id: folderPicker
        property var field
        title: i18n("Choose a diagnostic report folder")
        onAccepted: field.text = panel.settings.localPath(selectedFolder)
    }
    SettingsSection {
        heading: i18n("Saved diagnostics")
        ReportFolderField {
            id: earlier
            objectName: "earlierReportFolder"
            label: i18n("Report folder")
        }
        ReportFolderField {
            id: later
            objectName: "laterReportFolder"
            label: i18n("Later report folder")
            description: i18n("Choose a second report to compare hardware and collection results.")
        }
        FormCard.FormButtonDelegate {
            objectName: "inspectSavedReport"
            text: i18n("Open report")
            enabled: earlier.text.startsWith("/") && !panel.report.busy
            onClicked: {
                panel.showResult = true
                panel.settings.inspectLocalReport(earlier.text, "")
            }
        }
        FormCard.FormButtonDelegate {
            objectName: "compareSavedReports"
            text: i18n("Compare reports")
            enabled: earlier.text.startsWith("/") && later.text.startsWith("/") && !panel.report.busy
            onClicked: {
                panel.showResult = true
                panel.settings.inspectLocalReport(earlier.text, later.text)
            }
        }
        Controls.BusyIndicator {
            Layout.alignment: Qt.AlignHCenter
            running: !!panel.report.busy
            visible: running
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            type: Kirigami.MessageType.Warning
            text: panel.showResult ? panel.report.message || "" : ""
            visible: text.length > 0
        }
    }
    InformationGrid {
        Layout.fillWidth: true
        sections: panel.showResult ? panel.report.sections || [] : []
    }
    SettingsSection {
        visible: panel.showResult && !panel.report.busy && (panel.report.sections || []).length > 0
        FormCard.FormButtonDelegate {
            objectName: "copyLocalReportSummary"
            text: i18n("Copy visible summary")
            icon.name: "edit-copy"
            onClicked: {
                panel.copyStatus = panel.settings.copyLocalReportSummary()
                        ? i18n("Copied to clipboard.")
                        : i18n("The summary could not be copied.")
            }
        }
        SettingsNote {
            objectName: "copyLocalReportStatus"
            text: panel.copyStatus
            visible: text.length > 0
        }
    }
}
