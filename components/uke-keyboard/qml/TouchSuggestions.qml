pragma ComponentBehavior: Bound

import QtQuick
import "Motion.js" as Motion
import QtQuick.Controls.Basic as Controls
import org.kde.kirigami as Kirigami

Item {
    id: bar

    required property list<string> words
    required property bool updating
    signal entryPressed()
    signal entryCanceled()
    signal chosen(string word)

    // The number of reusable cells depends only on the logical dock width.
    // Even long words cannot resize a neighbour or move a pressed target.
    function slotsForWidth(w) {
        return Math.max(1, Math.min(12, Math.round(w / 144)))
    }
    readonly property int capacity: slotsForWidth(width)

    Repeater {
        model: bar.visible ? bar.capacity : 0

        Controls.ToolButton {
            id: cell
            required property int index
            property string heldWord: ""
            objectName: "touch-suggestion-" + index
            x: Math.round(index * bar.width / bar.capacity)
            width: Math.round((index + 1) * bar.width / bar.capacity) - x
            height: bar.height
            text: bar.words[index] ?? ""
            visible: text.length > 0
            focusPolicy: Qt.NoFocus
            onPressed: {
                heldWord = bar.updating ? "" : text
                if (heldWord)
                    bar.entryPressed()
            }
            onCanceled: {
                heldWord = ""
                bar.entryCanceled()
            }
            onClicked: {
                if (!bar.updating && heldWord && heldWord === text)
                    bar.chosen(heldWord)
                else
                    bar.entryCanceled()
                heldWord = ""
            }

            contentItem: Text {
                id: label
                text: cell.text
                textFormat: Text.PlainText
                renderType: Text.NativeRendering
                color: cell.palette.buttonText
                horizontalAlignment: Text.AlignHCenter
                verticalAlignment: Text.AlignVCenter
                elide: Text.ElideRight
                maximumLineCount: 1
                onTextChanged: {
                    reveal.stop()
                    opacity = 1
                    if (label.text && bar.visible && Kirigami.Units.shortDuration > 0)
                        reveal.start()
                }
                NumberAnimation {
                    id: reveal
                    target: label
                    property: "opacity"
                    from: 0.4
                    to: 1
                    duration: Motion.duration(Math.min(120, Kirigami.Units.shortDuration), bar.Window.window?.motionRate)
                    easing.type: Easing.OutQuad
                }
            }
        }
    }
}
