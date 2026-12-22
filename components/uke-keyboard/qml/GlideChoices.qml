pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

RowLayout {
    id: choices

    required property list<string> words
    property string buttonPrefix: "glide-alternative-"
    signal entryPressed()
    signal entryCanceled()
    signal chosen(int index)
    spacing: 0

    Repeater {
        model: choices.words
        Controls.ToolButton {
            required property string modelData
            required property int index
            objectName: choices.buttonPrefix + index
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
            onPressed: choices.entryPressed()
            onCanceled: choices.entryCanceled()
            onClicked: choices.chosen(index)
        }
    }
}
