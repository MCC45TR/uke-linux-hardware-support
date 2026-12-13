import QtQuick
import QtQuick.Controls

ApplicationWindow {
    visibility: Window.FullScreen

    TextField {
        id: ordinary
        x: 200
        y: 180
        width: 400
        height: 40
        text: "keyboa"
        focus: true
        onTextChanged: {
            if (activeFocus && text === "keyboard")
                console.warn("UKE_TOOLS_CANDIDATE")
            if (activeFocus && text === "keyboard😀")
                console.warn("UKE_TOOLS_EMOJI")
        }
        Component.onCompleted: cursorPosition = text.length
    }

    TextField {
        x: 200
        y: 280
        width: 400
        height: 40
        echoMode: TextInput.Password
        onActiveFocusChanged: if (activeFocus) console.warn("UKE_TOOLS_PASSWORD")
    }
}
