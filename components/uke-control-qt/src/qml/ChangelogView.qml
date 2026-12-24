// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

ColumnLayout {
    id: view
    required property var settings
    readonly property var changelog: settings.changelog
    readonly property string query: normalized(search.text)
    readonly property var applications: matching(changelog.entries || [])
    readonly property var kernels: matching(changelog.kernel_releases || [])
    readonly property int pageSize: 12
    property int shown: pageSize
    onQueryChanged: shown = pageSize
    spacing: Kirigami.Units.largeSpacing

    function normalized(text) {
        return text.trim().toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "").replace(/ı/g, "i")
    }
    function matching(cards) {
        if (!query) return cards
        const words = query.split(/\s+/)
        return cards.filter(card => {
            const content = normalized([card.key, card.title, card.message, card.sourceText,
                ...(card.rows || []).map(row => row.title)].join(" "))
            return words.every(word => content.includes(word))
        })
    }

    Kirigami.InlineMessage {
        Layout.fillWidth: true
        visible: text.length > 0
        text: view.changelog.message || ""
    }
    Kirigami.SearchField {
        id: search
        objectName: "releaseSearch"
        Layout.fillWidth: true
        placeholderText: i18n("Search by version or keyword")
        Accessible.name: i18n("Search release notes")
    }
    Kirigami.PlaceholderMessage {
        visible: !view.applications.length && !view.kernels.length
        Layout.fillWidth: true
        text: i18n("No matching releases")
        helpfulAction: Kirigami.Action {
            text: i18n("Clear search")
            onTriggered: search.clear()
        }
    }
    Kirigami.Heading {
        visible: view.applications.length > 0
        Layout.fillWidth: true
        wrapMode: Text.Wrap
        level: 2
        text: i18n("Uke Control changes")
    }
    InformationGrid {
        objectName: "applicationReleases"
        Layout.maximumWidth: Number.POSITIVE_INFINITY
        Layout.margins: 0
        minimumTileWidth: Kirigami.Units.gridUnit * 21
        sections: view.applications.slice(0, view.shown)
    }
    Controls.Button {
        objectName: "showOlderReleases"
        Layout.alignment: Qt.AlignHCenter
        visible: view.shown < view.applications.length
        text: i18n("Show older releases")
        onClicked: view.shown += view.pageSize
    }
    Kirigami.Heading {
        visible: view.kernels.length > 0
        Layout.fillWidth: true
        wrapMode: Text.Wrap
        level: 2
        text: i18n("Kernel changes")
    }
    InformationGrid {
        objectName: "kernelReleases"
        Layout.maximumWidth: Number.POSITIVE_INFINITY
        Layout.margins: 0
        minimumTileWidth: Kirigami.Units.gridUnit * 21
        sections: view.kernels
    }
}
