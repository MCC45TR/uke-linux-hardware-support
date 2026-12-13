import QtQuick
import QtQuick.Controls

ApplicationWindow {
    id: probe

    property string expectedText: "\u011f"
    property string firstText: "\u011f"
    property bool acknowledgeFirstKey: false
    property bool fullScreenTarget: false
    property bool initialEditorFocus: true

    width: 480
    height: 280
    visibility: fullScreenTarget ? Window.FullScreen : Window.Windowed

    TextField {
        anchors.centerIn: parent
        focus: probe.initialEditorFocus

        onTextChanged: {
            if (!activeFocus)
                return
            if (probe.acknowledgeFirstKey && text === probe.firstText)
                probe.title = "uke-panel-first-key-received"
            if (text === probe.expectedText)
                Qt.exit(Screen.name === "Virtual-0" && Screen.virtualX === 0 ? 42 : 43)
        }
    }
}
