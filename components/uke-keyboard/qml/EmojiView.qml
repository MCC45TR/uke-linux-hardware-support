pragma ComponentBehavior: Bound
import QtQuick
import "Motion.js" as Motion
import org.kde.kirigami as Kirigami

Loader {
    id: view
    objectName: "emoji-view"
    property bool compact: false
    property int selection: -1
    readonly property int count: item?.count ?? 0
    readonly property bool canBrowse: !!item && item.categoryCount > 1 && !item.choosingGroup
    readonly property bool ready: active && count > 0
    property real progressShown: 0
    signal chosen(string glyph)
    signal entryPressed()
    signal entryCanceled()
    signal groupSelected()

    function glyph(index) {
        if (item?.choosingGroup) {
            item.chooseGroup(index)
            return ""
        }
        if (canBrowse && index === count) {
            groupSelected()
            item.choosingGroup = true
            return ""
        }
        return item?.glyph(index) ?? ""
    }

    asynchronous: true
    onReadyChanged: {
        reveal.stop()
        if (!ready)
            progressShown = 0
        else if (Kirigami.Units.shortDuration === 0)
            progressShown = 1
        else
            reveal.start()
    }
    NumberAnimation {
        id: reveal
        target: view
        property: "progressShown"
        from: 0
        to: 1
        duration: Motion.duration(Kirigami.Units.longDuration, view.Window.window?.motionRate)
        easing.type: Easing.OutCubic
    }
    // A single clock reveals the visible rows. No shimmer or delegate
    // timers are left behind once the viewport is populated.
    Item {
        id: skeleton
        objectName: "emoji-placeholder"
        anchors.fill: parent
        clip: true
        visible: view.active && view.progressShown < 1
        EmojiLayout {
            id: layout
            width: skeleton.width
            height: skeleton.height
            compact: view.compact
            hasStrip: !view.item || view.item.stripSize > 0
            quickCount: view.item?.quick.length ?? 24
        }
        Repeater {
            model: skeleton.visible ? Math.min(layout.quickCount, layout.columns * layout.rows) : 0
            delegate: Rectangle {
                required property int index
                x: layout.left + (index % layout.columns + 0.5) * layout.cellWidth - width / 2
                y: layout.top + (Math.floor(index / layout.columns) + 0.5) * layout.cellHeight - height / 2
                width: Math.min(23, layout.cellHeight * 0.56, layout.cellWidth * 0.56)
                height: width
                radius: width / 2
                color: Kirigami.Theme.textColor
                opacity: 0.10 * (1 - layout.revealAt(index, view.progressShown))
            }
        }
    }
    source: Qt.resolvedUrl("EmojiPane.qml")
    onLoaded: {
        item.compact = Qt.binding(() => view.compact)
        item.selection = Qt.binding(() => view.selection)
        item.reveal = Qt.binding(() => view.progressShown)
        item.chosen.connect(view.chosen)
        item.entryPressed.connect(view.entryPressed)
        item.entryCanceled.connect(view.entryCanceled)
        item.groupSelected.connect(view.groupSelected)
    }
}
