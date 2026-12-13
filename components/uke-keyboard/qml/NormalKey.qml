pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Controls.impl as ControlImpl

Controls.Button {
    id: key

    property real surfaceOpacity: 1
    property url symbol
    property string hint

    focusPolicy: Qt.NoFocus
    padding: 2

    background: Rectangle {
        anchors.fill: parent
        anchors.margins: Math.max(1, Math.round(key.height * 0.045))
        color: Qt.alpha(key.down || key.checked ? key.palette.highlight : Qt.lighter(key.palette.window, 1.12),
                        key.surfaceOpacity)
        radius: Math.max(2, Math.round(key.height * 0.045))
    }
    contentItem: Item {
        readonly property color foreground: key.down || key.checked ? key.palette.highlightedText : key.palette.buttonText

        Text {
            anchors.fill: parent
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            visible: key.symbol.toString().length === 0
            color: parent.foreground
            text: key.text
            font.pixelSize: Math.max(9, Math.min(23, key.height * 0.40, key.width * (text.length > 1 ? 0.24 : 0.55)))
        }
        Text {
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.rightMargin: 3
            text: key.hint
            color: parent.foreground
            opacity: 0.8
            font.pixelSize: Math.max(8, Math.min(16, key.height * 0.23))
        }
        ControlImpl.ColorImage {
            anchors.centerIn: parent
            width: Math.min(23, parent.width * 0.66, parent.height * 0.52)
            height: width
            sourceSize: Qt.size(width, height)
            source: key.symbol
            color: parent.foreground
        }
    }
}
