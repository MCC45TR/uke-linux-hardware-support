pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic as Controls
import org.kde.kirigami as Kirigami

Item {
    id: gallery
    objectName: "clipboard-gallery"
    property list<string> files
    property list<string> dimensions
    property bool loading: true
    property int zoomed: -1
    property int selection: -1

    function populate(urls, sizes) {
        dimensions = sizes
        files = urls
        loading = false
    }

    function moveSelection(step) {
        if (!files.length)
            return
        selection = selection < 0 ? (step < 0 ? files.length - 1 : 0)
            : (selection + files.length + step) % files.length
        if (zoomed >= 0)
            zoomed = selection
        else
            grid.positionViewAtIndex(selection, GridView.Contain)
    }

    function activateSelection() {
        if (!files.length)
            return
        if (selection < 0) selection = 0
        zoomed = zoomed >= 0 ? -1 : selection
    }

    onZoomedChanged: {
        if (zoomed < 0 && selection >= 0)
            Qt.callLater(() => grid.positionViewAtIndex(selection, GridView.Contain))
    }

    Controls.Label {
        anchors.centerIn: parent
        width: parent.width
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        visible: !gallery.files.length
        text: gallery.loading ? qsTr("Loading images…") : qsTr("Image preview unavailable")
    }

    component Preview: Controls.AbstractButton {
        id: card
        required property int row
        property bool enlarged: false
        readonly property alias status: photo.status
        objectName: enlarged ? "clipboard-enlarged" : "clipboard-image-" + row
        focusPolicy: Qt.NoFocus
        Accessible.name: (enlarged ? qsTr("Zoom out") : qsTr("Zoom in")) + " " + (gallery.dimensions[row] ?? "")
        background: Rectangle {
            anchors.fill: parent
            anchors.margins: Kirigami.Units.smallSpacing / 2
            radius: Math.min(Kirigami.Units.cornerRadius, height / 5)
            color: Qt.alpha(Kirigami.Theme.textColor, 0.06)
            border.width: card.pressed || gallery.selection === card.row ? 2 : 0
            border.color: Kirigami.Theme.highlightColor
        }
        contentItem: Item {
            Image {
                id: photo
                anchors.fill: parent
                anchors.margins: Kirigami.Units.smallSpacing
                anchors.bottomMargin: caption.height + Kirigami.Units.smallSpacing
                sourceSize: card.enlarged ? Qt.size(1024, 512) : Qt.size(192, 144)
                source: gallery.files[card.row] ?? ""
                asynchronous: true
                cache: false
                fillMode: Image.PreserveAspectFit
                smooth: true
            }
            Controls.Label {
                id: caption
                anchors.bottom: parent.bottom
                anchors.bottomMargin: Kirigami.Units.smallSpacing
                anchors.horizontalCenter: parent.horizontalCenter
                text: photo.status === Image.Error ? qsTr("Removed") : gallery.dimensions[card.row] ?? ""
                font: Kirigami.Theme.smallFont
            }
        }
        onClicked: {
            gallery.selection = row
            gallery.activateSelection()
        }
    }

    GridView {
        id: grid
        anchors.fill: parent
        visible: gallery.zoomed < 0
        clip: true
        cacheBuffer: 0
        boundsBehavior: Flickable.StopAtBounds
        cellWidth: Math.max(1, Math.floor(width / Math.max(1, Math.floor(width / 126))))
        cellHeight: Math.max(1, Math.min(146, height))
        model: visible ? gallery.files.length : 0
        delegate: Preview {
            required property int index
            row: index
            width: grid.cellWidth
            height: grid.cellHeight
        }
        Controls.ScrollBar.vertical: Controls.ScrollBar {}
    }
    Loader {
        anchors.fill: parent
        active: gallery.zoomed >= 0
        sourceComponent: Preview {
            enlarged: true
            row: gallery.zoomed
        }
    }
}
