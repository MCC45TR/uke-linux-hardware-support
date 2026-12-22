pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls.Basic as Controls
import org.kde.kirigami as Kirigami

Item {
    id: pane

    property real reveal: 1
    property bool compact: false
    property int selection: -1
    readonly property bool loaded: catalog.status === Loader.Ready
    readonly property int count: choosingGroup ? tabs.count : grid.count
    property bool choosingGroup: false
    property int group: 0
    readonly property list<string> quick: ["😀", "😂", "🙂", "😍", "😅", "😎", "🤔", "😢",
                                           "👍", "👎", "👏", "🙏", "❤️", "🎉", "✨", "🔥",
                                           "✅", "❌", "👀", "💡", "💯", "🙌", "🤝", "☕"]
    readonly property int categoryCount: 1 + (catalog.item?.categories.length ?? 0)
    readonly property int tabSize: layout.tabSize
    readonly property int stripSize: layout.hasStrip ? tabSize : 0
    EmojiLayout {
        id: layout
        width: pane.width
        height: pane.height
        compact: pane.compact
        quick: !pane.group
        quickCount: pane.quick.length
        hasStrip: catalog.status !== Loader.Error && (!pane.loaded || pane.categoryCount > 1)
    }
    signal chosen(string glyph)
    signal entryPressed()
    signal entryCanceled()
    signal groupSelected()

    function glyph(index) {
        if (index < 0 || index >= count)
            return ""
        return group ? catalog.item?.glyph(index) ?? "" : quick[index]
    }
    function chooseGroup(index) {
        if (!loaded || index < 0 || index >= categoryCount)
            return
        groupSelected()
        choosingGroup = false
        if (index)
            catalog.item.group = index - 1
        group = index
        if (!index)
            catalog.item.group = -1
        grid.positionViewAtBeginning()
        if (!compact)
            tabs.positionViewAtIndex(index, ListView.Contain)
    }
    onSelectionChanged: {
        if (selection < 0 || selection >= count)
            return
        if (choosingGroup)
            tabs.positionViewAtIndex(selection, ListView.Contain)
        else
            grid.positionViewAtIndex(selection, GridView.Contain)
    }

    // The optional desktop plugin is a separate import. A minimal desktop
    // without it still gets the original quick set, created only on demand.
    Loader {
        id: catalog
        objectName: "emoji-catalog"
        // Finish the outer async loader with a usable quick grid first.
        active: false
        Component.onCompleted: Qt.callLater(loadCategories)
        function loadCategories() { active = true }
        asynchronous: true
        source: "EmojiCatalog.qml"
    }

    component GlyphButton: Controls.ToolButton {
        id: button
        focusPolicy: Qt.NoFocus
        padding: 0
        contentItem: Text {
            text: button.text
            font.family: "Noto Color Emoji"
            font.pixelSize: Math.max(10, Math.min(26, Math.floor(Math.min(button.width, button.height) * 0.58)))
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
        }
        background: Rectangle {
            radius: Math.min(Kirigami.Units.cornerRadius, height / 4)
            color: Qt.alpha(Kirigami.Theme.highlightColor,
                            button.down ? 0.34 : button.highlighted ? 0.20 : button.hovered ? 0.12 : 0)
        }
        Controls.ToolTip.visible: hovered && Accessible.name.length > 0
        Controls.ToolTip.delay: 600
        Controls.ToolTip.text: Accessible.name
    }

    ListView {
        id: tabs
        objectName: "emoji-groups"
        visible: (!pane.compact || pane.choosingGroup) && pane.stripSize > 0
        x: layout.left
        width: Math.max(0, pane.width - x)
        height: pane.stripSize
        clip: true
        orientation: ListView.Horizontal
        boundsBehavior: Flickable.StopAtBounds
        model: visible ? pane.categoryCount : 0
        delegate: GlyphButton {
            required property int index
            objectName: "emoji-group-" + index
            width: pane.compact ? Math.max(36, Math.min(52, Math.floor(tabs.width / Math.max(1, tabs.count))))
                                : Math.max(38, Math.floor(tabs.width / Math.max(1, tabs.count)))
            height: tabs.height
            text: index ? (catalog.item?.icon(index - 1) ?? "") : "⭐"
            Accessible.name: index ? (catalog.item?.categories[index - 1] ?? "") : qsTr("Quick access")
            highlighted: (pane.choosingGroup && pane.selection >= 0 ? pane.selection : pane.group) === index
            onClicked: pane.chooseGroup(index)
        }
    }
    Controls.ToolButton {
        objectName: "emoji-categories"
        visible: pane.compact && pane.stripSize > 0
        enabled: pane.categoryCount > 1
        focusPolicy: Qt.NoFocus
        width: pane.stripSize
        height: pane.height
        icon.name: pane.choosingGroup ? "arrow-left" : "view-grid"
        icon.source: pane.choosingGroup ? "icons/arrow-left.svg" : "icons/emoji-grid.svg"
        Accessible.name: qsTr("Emoji categories")
        highlighted: pane.choosingGroup || pane.selection === grid.count
        onClicked: {
            pane.groupSelected()
            pane.choosingGroup = !pane.choosingGroup
        }
    }
    Rectangle {
        visible: !pane.compact && pane.stripSize > 0
        y: pane.stripSize
        width: pane.width
        height: 1
        color: Qt.alpha(Kirigami.Theme.textColor, 0.12)
    }

    GridView {
        id: grid
        objectName: "emoji-grid"
        x: layout.left
        visible: !pane.choosingGroup
        y: layout.top
        width: Math.max(0, pane.width - x)
        height: Math.max(0, pane.height - y)
        cellWidth: layout.cellWidth
        cellHeight: layout.cellHeight
        flow: pane.compact ? GridView.FlowTopToBottom : GridView.FlowLeftToRight
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        cacheBuffer: 0
        currentIndex: -1
        model: pane.group && pane.loaded ? catalog.item.entries : pane.quick
        delegate: GlyphButton {
            required property int index
            required property var model
            objectName: "emoji-" + index
            width: grid.cellWidth
            height: grid.cellHeight
            text: model.display ?? model.modelData ?? ""
            Accessible.name: model.toolTip ?? text
            opacity: layout.revealAt(index, pane.reveal)
            highlighted: pane.selection === index
            onPressed: pane.entryPressed()
            onCanceled: pane.entryCanceled()
            onClicked: pane.chosen(text)
        }
    }
}
