import QtQuick
import QtQuick.Controls

ApplicationWindow {
    id: window
    title: "Keyboard clearance fixture"
    visibility: Window.Maximized

    function report() {
        console.info("UKE_CLEARANCE", height, editor.activeFocus, editor.text)
    }
    onHeightChanged: Qt.callLater(report)

    TextField {
        id: editor
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: 24
        height: 42
        onActiveFocusChanged: Qt.callLater(window.report)
        onTextChanged: Qt.callLater(window.report)
    }
}
