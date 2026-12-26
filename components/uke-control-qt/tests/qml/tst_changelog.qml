// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as App

Item {
    width: 460
    height: 760
    function i18n(text) { return text }
    function i18nc(context, text) { return text }
    QtObject {
        id: fixture
        property var changelog: ({
            message: "",
            entries: Array.from({ length: 31 }, (_, n) => ({
                key: "Qt 1." + (31 - n) + ".0", title: "Güncelleme", message: "Aralık",
                sourceText: "Software update", rows: [{ title: "Klavye k" + n, value: "" }]
            })),
            kernel_releases: [{ key: "7.3.9 → 7.4.0", title: "Linux", rows: [{title: "Camera", value: ""}] }]
        })
    }
    App.ChangelogView { id: view; width: parent.width; settings: fixture }
    TestCase {
        name: "ReleaseHistory"
        when: windowShown
        function test_browseAndFilter() {
            const app = findChild(view, "applicationReleases")
            const older = findChild(view, "showOlderReleases")
            const search = findChild(view, "releaseSearch")
            compare(app.sections.length, 12)
            verify(older.visible)
            older.clicked()
            compare(app.sections.length, 24)
            older.clicked()
            compare(app.sections.length, 31)
            verify(!older.visible)
            search.text = "KLAVYE K30"
            compare(app.sections.length, 1)
            compare(app.sections[0].key, "Qt 1.1.0")
            search.text = "1.29.0"
            compare(app.sections.length, 1)
            search.text = "guncelleme"
            compare(view.applications.length, 31)
            search.text = "software update"
            compare(view.applications.length, 31)
            search.text = "camera"
            compare(view.applications.length, 0)
            compare(view.kernels.length, 1)
            search.text = "no-match"
            compare(view.kernels.length, 0)
            compare(view.applications.length, 0)
            search.clear()
            compare(app.sections.length, 12)
        }
    }
}
