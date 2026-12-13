pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import org.kde.kirigami as Kirigami

KeyboardPopup {
    id: picker

    signal chosen(string locale)
    property var locales: []

    function present(available, current, anchor) {
        locales = available
        choices.currentIndex = current
        placeAt(anchor)
        open()
        Qt.callLater(() => choices.positionViewAtIndex(current, ListView.Center))
    }

    function moveSelection(delta) {
        if (locales.length > 0) {
            choices.currentIndex = (choices.currentIndex + delta + locales.length) % locales.length
            choices.positionViewAtIndex(choices.currentIndex, ListView.Contain)
        }
    }

    function activateSelection() {
        if (choices.currentIndex >= 0 && choices.currentIndex < locales.length) {
            chosen(locales[choices.currentIndex])
            close()
        }
    }

    readonly property int rowHeight: Math.max(40, Kirigami.Units.gridUnit * 2)
    width: Math.max(0, Math.min(Kirigami.Units.gridUnit * 15, parent.width - 2 * padding))
    height: Math.max(0, Math.min(parent.height - 2 * padding, locales.length * rowHeight + topPadding + bottomPadding))
    onClosed: locales = []

    contentItem: ListView {
        id: choices
        clip: true
        model: picker.locales
        ScrollBar.vertical: ScrollBar {}
        delegate: ItemDelegate {
            required property string modelData
            required property int index

            width: choices.width
            height: picker.rowHeight
            focusPolicy: Qt.NoFocus
            highlighted: index === choices.currentIndex
            objectName: "keyboard-language-" + modelData
            text: {
                if (modelData === "tr_TR")
                    return qsTr("Turkish Q")
                if (modelData === "tr_TR@f")
                    return qsTr("Turkish F")
                const locale = Qt.locale(modelData)
                return locale.nativeTerritoryName
                        ? locale.nativeLanguageName + " (" + locale.nativeTerritoryName + ")"
                        : locale.nativeLanguageName
            }
            onClicked: {
                picker.chosen(modelData)
                picker.close()
            }
        }
    }
}
