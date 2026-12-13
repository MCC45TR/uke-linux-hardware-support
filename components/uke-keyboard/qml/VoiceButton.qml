pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls.Basic as Controls

Controls.ToolButton {
    id: button
    objectName: "keyboard-dictation"

    required property int status
    readonly property bool busy: status >= 1 && status <= 3
    readonly property string description: {
        switch (status) {
        case 1: return qsTr("Opening microphone. Cancel dictation")
        case 2: return qsTr("Listening. Stop dictation")
        case 3: return qsTr("Recognizing speech. Cancel dictation")
        case 4: return qsTr("No speech recognized")
        case 5: return qsTr("Dictation unavailable")
        default: return qsTr("Dictate")
        }
    }

    focusPolicy: Qt.NoFocus
    implicitWidth: busy ? Math.max(46, contentItem.implicitWidth + 16) : 36
    icon.name: status === 0 ? "audio-input-microphone"
             : status >= 4 ? "dialog-information" : ""
    text: status === 2 ? qsTr("Stop") : busy ? qsTr("Cancel") : ""
    highlighted: status === 2
    Accessible.name: description
    Controls.ToolTip.visible: hovered || status >= 4
    Controls.ToolTip.text: description
    Controls.ToolTip.delay: status >= 4 ? 0 : 450
}
