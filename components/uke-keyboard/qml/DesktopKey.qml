import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Controls.impl as ControlImpl
import QtQuick.Shapes

Controls.Control {
    id: key

    required property string caption
    property url symbol
    property string hint: ""
    readonly property real cornerRadius: Math.min(7, Math.max(2, Math.min(width, height) * 0.13))
    property bool held: false
    property real letterScale: 1
    property bool latched: false
    property real isoShoulder: 0
    property real isoStepHeight: 0
    readonly property color surfaceColor: held ? palette.highlight : Qt.lighter(palette.window, 1.12)
    signal changed(bool pressed)

    function setHeld(pressed) {
        if (held === pressed)
            return
        held = pressed
        changed(pressed)
    }

    focusPolicy: Qt.NoFocus
    leftPadding: isoShoulder
    Accessible.role: Accessible.Button
    Accessible.name: caption
    Accessible.description: hint
    Accessible.checked: latched
    onVisibleChanged: if (!visible && held) setHeld(false)
    onEnabledChanged: if (!enabled && held) setHeld(false)
    Accessible.onPressAction: {
        if (!held) {
            setHeld(true)
            setHeld(false)
        }
    }

    background: Item {
        Rectangle {
            anchors.fill: parent
            visible: key.isoShoulder === 0
            radius: key.cornerRadius
            color: key.latched && !key.held ? Qt.tint(key.surfaceColor, Qt.alpha(key.palette.highlight, 0.17)) : key.surfaceColor
            border.color: key.palette.highlight
            border.width: key.latched ? 1 : 0
        }

        Loader {
            anchors.fill: parent
            active: key.isoShoulder > 0
            sourceComponent: Shape {
                preferredRendererType: Shape.CurveRenderer
                ShapePath {
                    id: enterOutline
                    readonly property real corner: Math.min(key.cornerRadius, key.isoShoulder / 2, key.isoStepHeight / 2)
                    fillColor: key.surfaceColor
                    strokeWidth: -1
                    startX: corner
                    startY: 0
                    PathLine { x: key.width - enterOutline.corner; y: 0 }
                    PathQuad { x: key.width; y: enterOutline.corner; controlX: x; controlY: 0 }
                    PathLine { x: key.width; y: key.height - enterOutline.corner }
                    PathQuad { x: key.width - enterOutline.corner; y: key.height; controlX: key.width; controlY: y }
                    PathLine { x: key.isoShoulder + enterOutline.corner; y: key.height }
                    PathQuad { x: key.isoShoulder; y: key.height - enterOutline.corner; controlX: x; controlY: key.height }
                    PathLine { x: key.isoShoulder; y: key.isoStepHeight + enterOutline.corner }
                    PathQuad { x: key.isoShoulder - enterOutline.corner; y: key.isoStepHeight; controlX: key.isoShoulder; controlY: y }
                    PathLine { x: enterOutline.corner; y: key.isoStepHeight }
                    PathQuad { x: 0; y: key.isoStepHeight - enterOutline.corner; controlX: 0; controlY: key.isoStepHeight }
                    PathLine { x: 0; y: enterOutline.corner }
                    PathQuad { x: enterOutline.corner; y: 0; controlX: 0; controlY: 0 }
                }
            }
        }
    }

    contentItem: Item {
        Loader {
            id: tip
            anchors.bottom: parent.bottom
            width: parent.width
            height: active ? Math.min(15, parent.height * 0.43) : 0
            active: key.hint.length > 0 && parent.height >= 24
            sourceComponent: Controls.Label {
                text: key.hint
                textFormat: Text.PlainText
                font.pixelSize: Math.max(8, height * 0.8)
                minimumPixelSize: 8
                fontSizeMode: Text.HorizontalFit
                elide: Text.ElideRight
                horizontalAlignment: Text.AlignHCenter
                verticalAlignment: Text.AlignVCenter
                color: key.held ? key.palette.highlightedText : key.palette.buttonText
            }
        }
        Controls.Label {
            anchors.bottomMargin: tip.height
            anchors.fill: parent
            visible: key.symbol.toString().length === 0
            text: key.caption
            font.pixelSize: Math.max(9, Math.min(15 * key.letterScale, key.width / 3 * key.letterScale, height * 0.68))
            fontSizeMode: Text.HorizontalFit
            minimumPixelSize: 8
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideRight
            color: key.held ? key.palette.highlightedText : key.palette.buttonText
        }
        ControlImpl.ColorImage {
            anchors.centerIn: parent
            anchors.verticalCenterOffset: -tip.height / 2
            width: Math.min(20, Math.floor((parent.height - tip.height) * 0.68), Math.floor(parent.width * 0.68))
            height: width
            source: key.symbol
            sourceSize: Qt.size(width, height)
            color: key.held ? key.palette.highlightedText : key.palette.buttonText
        }
    }

    MultiPointTouchArea {
        anchors.fill: parent
        containmentMask: key.isoShoulder > 0 ? isoMask : null
        // The pointer generated by the adjacent touchpad shares this seat.
        // A touch-only key cannot be pressed by the pointer it controls.
        mouseEnabled: false
        minimumTouchPoints: 1
        maximumTouchPoints: 1
        onGestureStarted: gesture => gesture.grab()
        onPressed: key.setHeld(true)
        onReleased: key.setHeld(false)
        onCanceled: key.setHeld(false)
    }

    QtObject {
        id: isoMask
        function contains(position: point): bool {
            return position.x >= 0 && position.x < key.width && position.y >= 0 && position.y < key.height
                && (position.y < key.isoStepHeight || position.x >= key.isoShoulder)
        }
    }

    Component.onDestruction: setHeld(false)
}
