// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

FormCard.FormCardPage {
    background: PageSurface {}
    id: catalogPage
    objectName: "catalogPage"
    required property var appWindow
    property int initialArea: -1
    property string initialQuery: ""
    readonly property var filteredGroups: backend.catalog(search.text, category.currentValue === undefined ? -1 : category.currentValue, kind.currentValue || "all")
    readonly property int resultCount: {
        let count = 0
        for (let group of filteredGroups) count += group.entries.length
        return count
    }
    title: i18n("Expert tools")
    function focusSearch() { search.forceActiveFocus() }
    Component.onCompleted: { if (initialArea < 0) Qt.callLater(focusSearch) }
    SafeText {
        text: i18n("Search technical actions by name, category or type.")
        icon.name: themeIcons.names["edit-find"]
    }
    Kirigami.SearchField {
        id: search
        objectName: "advancedSearch"
        Layout.fillWidth: true
        Layout.maximumWidth: Kirigami.Units.gridUnit * 30
        Layout.alignment: Qt.AlignHCenter
        Layout.leftMargin: Kirigami.Units.largeSpacing
        Layout.rightMargin: Kirigami.Units.largeSpacing
        text: catalogPage.initialQuery
        placeholderText: i18n("Name, description or action ID…")
        Accessible.name: i18n("Search expert tools")
    }
    FormCard.FormCard {
        FormCard.FormComboBoxDelegate {
            id: category
            objectName: "catalogCategory"
            text: i18n("Category")
            Accessible.name: text
            Accessible.description: currentText
            model: [{title: i18n("All categories"), value: -1}].concat(backend.areas.map(area => ({title: area.title, value: area.index})))
            textRole: "title"
            valueRole: "value"
            currentIndex: catalogPage.initialArea + 1
            displayMode: catalogPage.width < Kirigami.Units.gridUnit * 35 ? FormCard.FormComboBoxDelegate.Dialog : FormCard.FormComboBoxDelegate.ComboBox
        }
        FormCard.FormComboBoxDelegate {
            id: kind
            objectName: "catalogKind"
            text: i18n("Action type")
            Accessible.name: text
            Accessible.description: currentText
            model: [
                {title: i18n("All types"), value: "all"},
                {title: i18n("Read information"), value: "read"},
                {title: i18n("Change settings or software"), value: "change"},
                {title: i18n("Files and sharing"), value: "files"},
                {title: i18n("Maintenance"), value: "maintenance"}
            ]
            textRole: "title"
            valueRole: "value"
            currentIndex: 0
            displayMode: category.displayMode
        }
    }
    FormCard.FormHeader { title: i18np("%1 matching action", "%1 matching actions", catalogPage.resultCount) }
    FormCard.FormCard {
        visible: catalogPage.resultCount === 0
        SafeText {
            text: i18n("No matching actions")
            description: i18n("Try a shorter phrase or reset the filters.")
            icon.name: themeIcons.names["edit-find"]
        }
        FormCard.FormButtonDelegate {
            objectName: "resetCatalog"
            text: i18n("Clear search and filters")
            icon.name: themeIcons.names["edit-clear"]
            Accessible.name: text
            onClicked: { search.text = ""; category.currentIndex = 0; kind.currentIndex = 0; search.forceActiveFocus() }
        }
    }
    Repeater {
        model: catalogPage.filteredGroups
        delegate: ColumnLayout {
            id: resultGroup
            required property var modelData
            Layout.fillWidth: true
            spacing: 0
            FormCard.FormHeader { title: resultGroup.modelData.title }
            FormCard.FormCard {
                Repeater {
                    model: resultGroup.modelData.entries
                    delegate: ActionRow {
                        required property var modelData
                        entry: modelData
                        onClicked: catalogPage.appWindow.openGuide(entry.id)
                    }
                }
            }
        }
    }
}
