pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

RowLayout {
    id: choices

    required property list<string> words
    signal chosen(int index)
    spacing: 0

    Repeater {
        model: choices.words
        Controls.ToolButton {
            required property string modelData
            required property int index
            objectName: "glide-alternative-" + index
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumWidth: 0
            text: modelData
            focusPolicy: Qt.NoFocus
            contentItem: Text {
                text: parent.text
                color: parent.palette.buttonText
                horizontalAlignment: Text.AlignHCenter
                verticalAlignment: Text.AlignVCenter
                elide: Text.ElideRight
            }
            onClicked: choices.chosen(index)
        }
    }
}
