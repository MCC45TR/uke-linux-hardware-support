import QtQuick
import QtQuick.Controls
import Uke.Keyboard.Native

Window {
    id: panel

    flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowDoesNotAcceptFocus
           | Qt.BypassWindowManagerHint
    width: 500
    height: 96
    visible: false
    color: palette.window

    Component.onCompleted: panel.visible = input.attach(panel, false)

    NativePanel {
        id: input
    }

    Button {
        anchors.fill: parent
        text: "ğ"
        focusPolicy: Qt.NoFocus
        onPressed: input.beginKey()
        onCanceled: input.cancelKey()
        onClicked: input.typeText(text)
    }
}
