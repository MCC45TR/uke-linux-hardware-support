pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.VirtualKeyboard.Components

// Give keys outside Qt's layout the same visual delegate as the text keys.
// The button owns input, so the passive BaseKey never commits a second event.
Controls.Button {
    id: button
    required property Component panelDelegate
    property string hint
    property bool blurred: false
    property real keyOpacity: 1
    readonly property Item face: faceLoader.item
    padding: 0
    focusPolicy: Qt.NoFocus
    contentItem: Item {}
    background: Loader {
        id: faceLoader
        sourceComponent: button.panelDelegate
        onLoaded: item.control = modelKey
        readonly property var surface: item?.background?.shadow ? item.background : null
        Binding {
            target: faceLoader.surface
            property: "color"
            when: button.blurred && !!target
            value: Qt.alpha(faceLoader.item?.color ?? button.palette.button, button.keyOpacity)
        }
        Binding {
            target: faceLoader.surface?.shadow ?? null
            property: "size"
            when: button.blurred && !!target
            value: 0
        }
        Binding {
            target: faceLoader.surface?.shadow ?? null
            property: "color"
            when: button.blurred && !!target
            value: "transparent"
        }
    }
    BaseKey {
        id: modelKey
        visible: false
        showPreview: false
        weight: 1
        text: button.text
        smallText: button.hint
        smallTextVisible: button.hint.length > 0
        uppercased: false
        active: button.down || button.checked
    }
    Rectangle {
        visible: button.checked
        anchors.fill: parent
        anchors.margins: button.face?.padding ?? 2
        color: Qt.alpha(button.palette.highlight, 0.10)
        radius: button.face?.radius ?? 3
        border.width: 1
        border.color: button.palette.highlight
    }
}
