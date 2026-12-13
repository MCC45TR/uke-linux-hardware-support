import QtQuick

Window {
    width: 340
    height: 130
    visibility: Window.Maximized
    color: "white"

    TextInput {
        id: editor
        anchors.fill: parent
        focus: true
        text: "test"
        font.pixelSize: 22
        cursorPosition: length

        Keys.onPressed: event => {
            if (event.key === Qt.Key_F5) {
                console.warn("UKE_PC_F5")
                event.accepted = true
            }
        }

        onTextChanged: if (text === "testĞ") console.warn("UKE_PC_SHIFT_TEXT")
        onSelectedTextChanged: if (selectedText === "testĞ") console.warn("UKE_PC_CTRL_SELECTION")
    }

    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.RightButton
        onPressed: console.warn("UKE_PC_RIGHT_CLICK")
        onWheel: console.warn("UKE_PC_SCROLL")
    }
}
