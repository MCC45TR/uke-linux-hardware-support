pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.bluezqt as BluezQt

Controls.ToolButton {
    id: bluetooth
    objectName: "keyboard-status-bluetooth"
    focusPolicy: Qt.NoFocus
    display: Controls.AbstractButton.IconOnly
    icon.source: "icons/bluetooth.svg"
    icon.width: 22
    icon.height: 22
    readonly property var manager: BluezQt.Manager
    readonly property var adapter: manager.usableAdapter ?? manager.adapters[0] ?? null
    Accessible.name: qsTr("Bluetooth")
    icon.name: !adapter?.powered ? "bluetooth-disabled-symbolic"
        : manager.connectedDevices.length ? "bluetooth-active-symbolic" : "bluetooth-symbolic"
    property Component details: ColumnLayout {
        Controls.Switch {
            text: bluetooth.Accessible.name
            enabled: !!bluetooth.adapter
            checked: bluetooth.adapter?.powered ?? false
            onClicked: if (bluetooth.adapter) bluetooth.adapter.powered = checked
        }
        Repeater {
            model: bluetooth.adapter?.powered ? bluetooth.manager.devices : []
            delegate: Controls.ItemDelegate {
                required property var modelData
                visible: !!modelData?.paired
                Layout.fillWidth: true
                highlighted: !!modelData?.connected
                icon.name: modelData?.icon || "bluetooth"
                text: modelData?.friendlyName || modelData?.name || ""
                onClicked: highlighted ? modelData.disconnectFromDevice() : modelData.connectToDevice()
            }
        }
    }
}
