// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Item {
    id: map
    required property var displays
    required property string here
    required property bool turkish
    required property bool keyboardNavigation
    signal selected(int index)
    readonly property rect bounds: {
        if (!displays.length) return Qt.rect(0, 0, 1, 1)
        const rects = displays.map(display => display.geometry)
        const left = Math.min(...rects.map(rect => rect.x))
        const top = Math.min(...rects.map(rect => rect.y))
        const right = Math.max(...rects.map(rect => rect.x + rect.width))
        const bottom = Math.max(...rects.map(rect => rect.y + rect.height))
        return Qt.rect(left, top, Math.max(1, right - left), Math.max(1, bottom - top))
    }
    readonly property real ratio: Math.max(0, Math.min(height / bounds.height, width / bounds.width))
    implicitHeight: Kirigami.Units.gridUnit * 5

    Item {
        id: topology
        anchors.centerIn: parent
        width: map.bounds.width * map.ratio
        height: map.bounds.height * map.ratio

        Repeater {
            model: map.displays
            delegate: Controls.AbstractButton {
                id: display
                required property var modelData
                required property int index
                readonly property rect geometry: modelData.geometry
                readonly property bool current: modelData.name === map.here
                readonly property real gap: Kirigami.Units.smallSpacing
                x: (geometry.x - map.bounds.x) * map.ratio + gap / 2
                y: (geometry.y - map.bounds.y) * map.ratio + gap / 2
                width: Math.max(1, geometry.width * map.ratio - gap)
                height: Math.max(1, geometry.height * map.ratio - gap)
                text: (current ? (map.turkish ? "Bu ekran" : "This display") :
                    (map.turkish ? "Diğer ekran" : "Other display")) + " · " + modelData.name
                hoverEnabled: true
                focusPolicy: map.keyboardNavigation ? Qt.StrongFocus : Qt.NoFocus
                onClicked: map.selected(index)
                Controls.ToolTip.visible: hovered
                Controls.ToolTip.text: text
                background: Rectangle {
                    radius: Kirigami.Units.cornerRadius
                    color: display.current ? Kirigami.Theme.backgroundColor : Kirigami.Theme.alternateBackgroundColor
                    border.color: display.activeFocus || display.hovered ? Kirigami.Theme.focusColor :
                        display.current ? Kirigami.Theme.highlightColor : Kirigami.Theme.disabledTextColor
                    border.width: display.current || display.hovered || display.activeFocus ? 2 : 1
                }
                contentItem: Column {
                    anchors.centerIn: parent
                    width: Math.max(0, display.width - 2 * display.gap)
                    spacing: display.gap / 2
                    Kirigami.Icon {
                        anchors.horizontalCenter: parent.horizontalCenter
                        source: "video-display"
                        visible: display.height >= Kirigami.Units.gridUnit * 2.5
                        width: Kirigami.Units.iconSizes.smallMedium
                        height: width
                    }
                    Controls.Label {
                        width: parent.width
                        text: display.modelData.name
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                        horizontalAlignment: Text.AlignHCenter
                        font.bold: display.current
                    }
                }
            }
        }
    }
}
