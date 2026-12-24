// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

FormCard.FormCardPage {
    background: PageSurface {}
    id: page
    objectName: "settingsSearchPage"
    required property var appWindow
    property Item lastButton
    readonly property var matches: appWindow.routes.search(search.text)
    title: i18n("Search settings")
    function focusSearch() { search.forceActiveFocus() }
    Component.onCompleted: Qt.callLater(focusSearch)
    Connections {
        target: page.appWindow.pageStack
        function onCurrentItemChanged() {
            if (page.appWindow.pageStack.currentItem === page) {
                Qt.callLater(() => {
                    if (page.appWindow.pageStack.currentItem === page)
                        (page.lastButton || search).forceActiveFocus()
                })
            }
        }
    }
    ColumnLayout {
        Layout.fillWidth: true
        Layout.maximumWidth: Kirigami.Units.gridUnit * 44
        Layout.alignment: Qt.AlignHCenter
        Layout.margins: Kirigami.Units.largeSpacing
        spacing: Kirigami.Units.largeSpacing
        Kirigami.SearchField {
            id: search
            objectName: "topicSearch"
            Layout.fillWidth: true
            placeholderText: i18n("Charging, keyboard, external display…")
            Accessible.name: i18n("Search settings")
            onTextChanged: page.lastButton = null
        }
        SettingsLinks {
            appWindow: page.appWindow
            entries: page.matches
            showPath: search.text.trim().length > 0
            heading: showPath ? "" : i18n("Quick access")
            prefix: "result_"
            onActivated: button => page.lastButton = button
        }
        Kirigami.PlaceholderMessage {
            Layout.fillWidth: true
            visible: page.matches.length === 0
            text: i18n("No matching settings")
            explanation: i18n("Try another name or search the expert tools.")
            helpfulAction: Kirigami.Action {
                text: i18n("Clear search")
                onTriggered: { search.clear(); page.focusSearch() }
            }
        }
        FormCard.FormCard {
            FormCard.FormButtonDelegate {
                text: i18n("Search expert tools")
                icon.name: themeIcons.names["utilities-terminal"]
                onClicked: {
                    page.lastButton = this
                    page.appWindow.searchCatalog(-1, search.text.trim())
                }
            }
        }
    }
}
