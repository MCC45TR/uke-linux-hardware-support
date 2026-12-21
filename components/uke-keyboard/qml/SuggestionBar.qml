pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

Controls.Control {
    id: bar

    property list<string> suggestions
    property bool emojiOpen: false
    property bool translucentBackground: false
    property int keyboardSelection: -1
    readonly property int entryCount: emojiOpen ? emojiView.count + (emojiView.canBrowse ? 1 : 0) : suggestions.length
    signal candidateChosen(int index)
    signal emojiRequested()
    signal emojiChosen(string emoji)
    property bool offerPad: false
    signal padRequested()
    signal entryPressed()
    signal entryCanceled()

    onEmojiOpenChanged: {
        viewport.contentX = 0
        keyboardSelection = -1
    }
    onSuggestionsChanged: keyboardSelection = -1

    function moveSelection(step) {
        const first = keyboardSelection < 0 ? (step > 0 ? 0 : entryCount) : keyboardSelection + step
        keyboardSelection = Math.max(0, Math.min(entryCount, first))
        if (emojiOpen)
            return
        const item = entries.itemAt(keyboardSelection)
        if (item) {
            viewport.contentX = Math.max(item.x + item.width - viewport.width,
                Math.min(viewport.contentX, item.x))
        }
    }

    function chooseSelection() {
        if (keyboardSelection === entryCount) {
            emojiOpen = !emojiOpen
            if (emojiOpen)
                emojiRequested()
        } else if (keyboardSelection >= 0) {
            if (emojiOpen) {
                const glyph = emojiView.glyph(keyboardSelection)
                if (!glyph)
                    return
                entryPressed()
                emojiChosen(glyph)
                emojiOpen = false
            } else {
                entryPressed()
                candidateChosen(keyboardSelection)
            }
        }
    }

    focusPolicy: Qt.NoFocus
    horizontalPadding: 6
    verticalPadding: 0
    implicitHeight: Math.max(40, implicitContentHeight)

    background: Rectangle {
        color: bar.translucentBackground ? "transparent" : bar.palette.window
    }

    contentItem: RowLayout {
        spacing: 4

        Flickable {
            id: viewport
            visible: !bar.emojiOpen

            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumWidth: 0
            clip: true
            contentWidth: candidateRow.implicitWidth
            contentHeight: height
            flickableDirection: Flickable.HorizontalFlick
            boundsBehavior: Flickable.StopAtBounds
            interactive: contentWidth > width

            Row {
                id: candidateRow

                height: viewport.height
                spacing: 2

                Repeater {
                    id: entries
                    model: bar.emojiOpen ? null : bar.suggestions

                    Controls.ToolButton {
                        required property int index
                        required property string modelData

                        objectName: "candidate-" + index
                        text: modelData
                        height: candidateRow.height
                        width: Math.min(implicitWidth, viewport.width)
                        focusPolicy: Qt.NoFocus
                        down: pressed || bar.keyboardSelection === index
                        onPressed: bar.entryPressed()
                        onCanceled: bar.entryCanceled()
                        onClicked: bar.candidateChosen(index)
                    }
                }
            }
        }

        EmojiView {
            id: emojiView
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumWidth: 0
            compact: true
            active: bar.emojiOpen && bar.visible
            visible: active
            selection: bar.keyboardSelection
            onGroupSelected: bar.keyboardSelection = -1
            onEntryPressed: bar.entryPressed()
            onEntryCanceled: bar.entryCanceled()
            onChosen: glyph => {
                bar.emojiChosen(glyph)
                bar.emojiOpen = false
            }
        }

        Controls.ToolButton {
            objectName: "request-static-pad"
            visible: bar.offerPad
            icon.name: "input-touchpad"
            Accessible.name: qsTr("Use tablet as touchpad")
            Controls.ToolTip.text: Accessible.name
            Controls.ToolTip.visible: hovered || down
            Layout.fillHeight: true
            Layout.minimumWidth: 40
            focusPolicy: Qt.NoFocus
            onClicked: bar.padRequested()
        }
        Controls.ToolButton {
            objectName: "emoji"
            icon.name: bar.emojiOpen ? "keyboard-enter" : "ime-emoji"
            icon.source: bar.emojiOpen ? "icons/enter.svg" : "icons/emoji.svg"
            Accessible.name: qsTr("Emoji")
            Layout.fillHeight: true
            Layout.minimumWidth: 40
            focusPolicy: Qt.NoFocus
            down: pressed || bar.keyboardSelection === bar.entryCount
            onClicked: {
                bar.emojiOpen = !bar.emojiOpen
                if (bar.emojiOpen)
                    bar.emojiRequested()
            }
        }
    }
}
