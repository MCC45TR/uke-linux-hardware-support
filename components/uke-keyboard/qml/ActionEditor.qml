pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts

ColumnLayout {
    id: editor
    required property var deck

    readonly property int slot: buttons.currentIndex
    readonly property var choices: deck ? deck.actions.slice(0, slot < 12 ? 12 : deck.actions.length) : []
    readonly property var selected: deck?.assignments[slot] ?? null

    Controls.ComboBox {
        id: buttons
        objectName: "action-slot"
        Layout.fillWidth: true
        Accessible.name: qsTr("Button")
        model: Array.from({length: 18}, (_, i) => i < 12 ? "F" + (i + 1)
            : i < 15 ? qsTr("Left button %1").arg(i - 11) : qsTr("Right button %1").arg(i - 14))
    }
    RowLayout {
        Controls.Label {
            text: qsTr("Action")
        }
        Controls.ComboBox {
            objectName: "action-choice"
            Layout.fillWidth: true
            Accessible.name: qsTr("Action")
            model: editor.choices.map(a => a[1])
            currentIndex: editor.choices.findIndex(a => a[2] === editor.selected?.[2])
            onActivated: index => editor.deck?.assign(editor.slot, index)
        }
    }
    Controls.Button {
        objectName: "action-reset"
        Layout.alignment: Qt.AlignRight
        text: qsTr("Reset button assignments")
        onClicked: editor.deck?.resetAssignments()
    }
}
