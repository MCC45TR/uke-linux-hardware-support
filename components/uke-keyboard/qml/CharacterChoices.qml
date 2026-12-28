pragma ComponentBehavior: Bound
import QtQuick
import "Motion.js" as Motion
import org.kde.kirigami as Kirigami

Item {
    id: picker
    objectName: "character-choices"
    required property var style
    property var choices: []
    property int selection: -1
    property rect pressedKey
    property rect start
    property real progress: 0
    readonly property int rows: choices.length > 8 ? 2 : 1
    readonly property int columns: Math.max(1, Math.ceil(choices.length / rows))
    readonly property real padding: Kirigami.Units.smallSpacing * 2
    readonly property bool topRow: pressedKey.y < pressedKey.height / 2
    readonly property real usableWidth: {
        if (!topRow)
            return width
        // Reserve the finger's space at either edge. For central keys, don't
        // halve the touch targets just to squeeze the grid onto one side.
        const side = Math.max(pressedKey.x, width - pressedKey.x - pressedKey.width)
        return side >= Math.min(width - 1.5 * pressedKey.width, 40 * columns + 3 * padding)
            ? side : width
    }
    readonly property real cell: Math.max(1, Math.min(58, (usableWidth - 3 * padding) / columns,
                                                       (height - 3 * padding) / rows))
    readonly property string selected: choices[selection] || ""
    readonly property real targetWidth: columns * cell + 2 * padding
    readonly property real targetHeight: rows * cell + 2 * padding
    readonly property real targetX: {
        if (topRow) {
            if (pressedKey.x + pressedKey.width + targetWidth <= width)
                return pressedKey.x + pressedKey.width
            if (pressedKey.x >= targetWidth)
                return pressedKey.x - targetWidth
        }
        return Math.max(0, Math.min(width - targetWidth, start.x + (start.width - targetWidth) / 2))
    }
    readonly property real targetY: Math.max(0, Math.min(height - targetHeight, pressedKey.y - targetHeight))
    visible: choices.length > 0
    z: 30
    anchors.fill: parent

    function present(key, options, preview) {
        // Read the painted bounds before visibility switches off the small cap.
        // Without previews the options still originate at the pressed key.
        const source = preview || key
        pressedKey = key.mapToItem(picker, Qt.rect(0, 0, key.width, key.height))
        start = source.mapToItem(picker, Qt.rect(0, 0, source.width, source.height))
        expand.stop()
        progress = Kirigami.Units.shortDuration ? 0 : 1
        choices = options
        // Keep the default near the cap, even for a right-edge key. A
        // stationary hold must always commit the corner hint.
        const col = Math.floor((start.x + start.width / 2 - targetX - padding) / cell)
        const row = Math.floor((start.y + start.height / 2 - targetY - padding) / cell)
        selection = Math.min(options.length - 1, Math.max(0, Math.min(rows - 1, row)) * columns
                             + Math.max(0, Math.min(columns - 1, col)))
        if (selection > 0) {
            const ordered = options.slice(1)
            ordered.splice(selection, 0, options[0])
            choices = ordered
        }
        if (progress < 1)
            expand.start()
    }

    function track(item, x, y) {
        // Keep hit targets fixed during expansion, including quick flicks.
        const p = item.mapToItem(grid, x, y)
        if (p.y < -padding || p.y > grid.height + padding || p.x < -padding || p.x > grid.width + padding)
            return
        const col = Math.max(0, Math.min(columns - 1, Math.floor(p.x / cell)))
        const row = Math.max(0, Math.min(rows - 1, Math.floor(p.y / cell)))
        selection = Math.min(choices.length - 1, row * columns + col)
    }

    onVisibleChanged: if (!visible) expand.stop()
    NumberAnimation {
        id: expand
        target: picker
        property: "progress"
        to: 1
        duration: Motion.duration(Kirigami.Units.longDuration, picker.Window.window?.motionRate)
        easing.type: Easing.OutCubic
    }

    // Continue the active style's preview instead of opening a modal surface.
    Loader {
        id: cap
        objectName: "choice-cap"
        active: picker.visible
        sourceComponent: picker.style?.characterPreviewDelegate ?? null
        x: picker.start.x + (picker.targetX - picker.start.x) * picker.progress
        y: picker.start.y + (picker.targetY - picker.start.y) * picker.progress
        width: picker.start.width + (picker.targetWidth - picker.start.width) * picker.progress
        height: picker.start.height + (picker.targetHeight - picker.start.height) * picker.progress
        Rectangle {
            anchors.fill: parent
            visible: !cap.item
            radius: Kirigami.Units.cornerRadius
            color: Kirigami.Theme.backgroundColor
        }
    }
    Item {
        id: mask
        anchors.fill: cap
        clip: picker.progress < 1
        opacity: Math.max(0, (picker.progress - 0.45) / 0.55)
        Item {
            id: grid
            objectName: "choice-grid"
            x: picker.targetX + picker.padding - mask.x
            y: picker.targetY + picker.padding - mask.y
            width: picker.cell * picker.columns
            height: picker.cell * picker.rows

            Rectangle {
                width: picker.cell
                height: width
                x: (picker.selection % picker.columns) * width
                y: Math.floor(picker.selection / picker.columns) * height
                radius: Math.min(width / 4, Kirigami.Units.cornerRadius)
                color: Kirigami.Theme.highlightColor
            }
            Repeater {
                model: picker.choices.length
                delegate: Text {
                    required property int index
                    x: (index % picker.columns) * width
                    y: Math.floor(index / picker.columns) * height
                    width: picker.cell
                    height: width
                    text: picker.choices[index] ?? ""
                    textFormat: Text.PlainText
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                    font.pixelSize: Math.round(picker.cell * 0.52)
                    color: index === picker.selection ? Kirigami.Theme.highlightedTextColor
                        : picker.style?.theme?.popupTextColor ?? Kirigami.Theme.textColor
                }
            }
        }
    }
}
