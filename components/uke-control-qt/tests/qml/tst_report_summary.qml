// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Uke

TestCase {
    name: "ReportSummary"
    when: windowShown
    visible: true
    width: 420
    height: 800

    function i18n(text) { return text }

    QtObject {
        id: model
        property var localReport: ({})
        property int copies: 0
        property url savedPath
        property int saves: 0
        function inspectLocalReport(report, later) {
            localReport = { busy: true }
        }
        function copyLocalReportSummary() {
            copies++
            return true
        }
        function saveLocalReportSummary(path) {
            savedPath = path
            saves++
            return true
        }
    }

    Uke.ReportInspector {
        id: report
        settings: model
        width: parent.width
    }

    function test_copyCurrentResultAndClearOnNewSelection() {
        const folder = findChild(report, "earlierReportFolder")
        const openReport = findChild(report, "inspectSavedReport")
        const copy = findChild(report, "copyLocalReportSummary")
        const save = findChild(report, "saveLocalReportSummary")
        const dialog = findChild(report, "localReportSaveDialog")
        const receipt = findChild(report, "localReportSummaryStatus")
        verify(!copy.visible && !save.visible)
        folder.text = "/local/report"
        openReport.clicked()
        verify(!copy.visible)
        model.localReport = { sections: [{ key: "summary", title: "Summary", rows: [] }] }
        verify(copy.visible && !receipt.visible)
        copy.clicked()
        compare(model.copies, 1)
        compare(receipt.text, "Copied to clipboard.")
        verify(save.visible)
        save.clicked()
        tryVerify(() => dialog.visible)
        dialog.selectedFile = "file:///tmp/test-summary.txt"
        dialog.accepted()
        dialog.close()
        compare(model.saves, 1)
        compare(model.savedPath.toString(), "file:///tmp/test-summary.txt")
        compare(receipt.text, "Saved the summary to a local file.")
        save.clicked()
        tryVerify(() => dialog.visible)
        folder.text = "/another/report"
        tryVerify(() => !dialog.visible)
        dialog.accepted()
        compare(model.saves, 1)
        verify(!copy.visible && !save.visible && !receipt.visible)
        openReport.clicked()
        model.localReport = { message: "Report unavailable" }
        verify(!copy.visible && !save.visible && !receipt.visible)
    }
}
