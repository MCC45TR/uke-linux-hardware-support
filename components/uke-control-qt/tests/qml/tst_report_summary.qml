// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Uke

TestCase {
    name: "ReportSummaryClipboard"
    when: windowShown
    visible: true
    width: 420
    height: 800

    function i18n(text) { return text }

    QtObject {
        id: model
        property var localReport: ({})
        property int copies: 0
        function inspectLocalReport(report, later) {
            localReport = { busy: true }
        }
        function copyLocalReportSummary() {
            copies++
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
        const receipt = findChild(report, "copyLocalReportStatus")
        verify(!copy.visible)
        folder.text = "/local/report"
        openReport.clicked()
        verify(!copy.visible)
        model.localReport = { sections: [{ key: "summary", title: "Summary", rows: [] }] }
        verify(copy.visible && !receipt.visible)
        copy.clicked()
        compare(model.copies, 1)
        compare(receipt.text, "Copied to clipboard.")
        folder.text = "/another/report"
        verify(!copy.visible && !receipt.visible)
        openReport.clicked()
        model.localReport = { message: "Report unavailable" }
        verify(!copy.visible && !receipt.visible)
    }
}
