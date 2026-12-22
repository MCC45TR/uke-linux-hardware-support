pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

ColumnLayout {
    id: share
    objectName: "clipboard-share"
    required property var picker
    property int row: -1
    property int selection: -1
    property list<string> devices
    property string body: ""
    property string phase: "loading"
    spacing: Kirigami.Units.smallSpacing

    function refresh(sourceRow) {
        row = sourceRow
        devices = []
        selection = -1
        body = ""
        phase = "loading"
        picker.shareToken = (picker.shareToken + 1) % 2147483647
        deadline.restart()
        picker.nativePanel.listShareTargets(picker.request, picker.revision, picker.shareToken, row)
    }
    function current(r, v, token) {
        return picker.opened && picker.sharing && r === picker.request
            && v === picker.revision && token === picker.shareToken
    }
    Connections {
        target: share.picker.nativePanel
        function onShareTargets(r, v, token, labels, text) {
            if (share.phase !== "loading" || !share.current(r, v, token))
                return
            deadline.stop()
            share.devices = labels
            share.body = text
            share.phase = labels.length ? "choose" : "empty"
        }
        function onShareResult(r, v, token, accepted) {
            if (share.phase !== "sending" || !share.current(r, v, token))
                return
            deadline.stop()
            share.phase = accepted ? "sent" : "failed"
        }
    }
    Timer {
        id: deadline
        interval: 4500
        onTriggered: share.phase = "failed"
    }
    RowLayout {
        Layout.fillWidth: true
        Controls.ToolButton {
            objectName: "share-back"
            focusPolicy: Qt.NoFocus
            icon.name: "arrow-left"
            icon.source: "icons/arrow-left.svg"
            Accessible.name: qsTr("Back to history")
            onClicked: share.picker.sharing = false
        }
        Controls.Label {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            text: "KDE Connect"
            font.bold: true
            elide: Text.ElideRight
        }
        Controls.ToolButton {
            objectName: "share-refresh"
            visible: ["choose", "empty", "failed"].includes(share.phase)
            focusPolicy: Qt.NoFocus
            text: qsTr("Refresh")
            onClicked: share.refresh(share.row)
        }
    }
    Controls.Label {
        Layout.fillWidth: true
        Layout.fillHeight: true
        Layout.margins: Kirigami.Units.mediumSpacing
        wrapMode: Text.Wrap
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        textFormat: Text.PlainText
        visible: share.phase !== "choose"
        text: share.phase === "loading" ? qsTr("Looking for paired devices…")
            : share.phase === "empty" ? qsTr("No paired devices available. Check KDE Connect and text sharing on both devices.")
            : share.phase === "sending" ? qsTr("Sending…")
            : share.phase === "sent" ? qsTr("Submitted to KDE Connect")
            : qsTr("Could not confirm sharing. Check the device before trying again.")
    }
    Rectangle {
        Layout.fillWidth: true
        Layout.leftMargin: Kirigami.Units.smallSpacing
        Layout.rightMargin: Kirigami.Units.smallSpacing
        Layout.preferredHeight: Math.min(share.height * 0.28, preview.implicitHeight + 12)
        visible: share.phase === "choose"
        radius: Kirigami.Units.cornerRadius
        color: Qt.alpha(Kirigami.Theme.textColor, 0.06)
        Flickable {
            anchors.fill: parent
            anchors.margins: 6
            clip: true
            contentHeight: preview.implicitHeight
            boundsBehavior: Flickable.StopAtBounds
            Controls.ScrollBar.vertical: Controls.ScrollBar {}
            Controls.Label {
                id: preview
                objectName: "share-preview"
                width: parent.width
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                text: share.body
            }
        }
    }
    ListView {
        id: list
        visible: share.phase === "choose"
        Layout.fillHeight: true
        Layout.fillWidth: true
        clip: true
        model: share.devices
        Controls.ScrollBar.vertical: Controls.ScrollBar {}
        delegate: Controls.ItemDelegate {
            id: device
            required property int index
            required property string modelData
            objectName: "share-target-" + index
            width: list.width
            focusPolicy: Qt.NoFocus
            highlighted: share.selection === index
            Accessible.name: modelData
            Accessible.selected: highlighted
            contentItem: Controls.Label {
                text: device.modelData
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
            }
            onClicked: share.selection = index
        }
    }
    Controls.Button {
        objectName: "share-send"
        Layout.fillWidth: true
        Layout.margins: Kirigami.Units.smallSpacing
        focusPolicy: Qt.NoFocus
        visible: share.phase === "choose"
        enabled: share.selection >= 0 && share.selection < share.devices.length
        highlighted: enabled
        text: qsTr("Send text")
        onClicked: {
            if (share.phase !== "choose" || !enabled)
                return
            share.phase = "sending"
            deadline.restart()
            const p = share.picker
            p.nativePanel.shareClipboardText(p.request, p.revision, p.shareToken, share.selection)
        }
    }
}
