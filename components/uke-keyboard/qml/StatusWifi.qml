pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.plasma.networkmanagement as NM

Controls.ToolButton {
    id: wifi
    objectName: "keyboard-status-wifi"
    focusPolicy: Qt.NoFocus
    Accessible.name: qsTr("Wi-Fi")
    icon.name: statusIcon.connectionIcon || "network-wireless-offline"
    NM.ConnectionIcon { id: statusIcon }
    property Component details: ColumnLayout {
        NM.EnabledConnections { id: radios }
        NM.Handler { id: handler }
        RowLayout {
            Controls.Switch {
                text: wifi.Accessible.name
                Layout.fillWidth: true
                enabled: radios.wirelessHwEnabled && radios.networkingEnabled
                checked: radios.wirelessEnabled
                onClicked: handler.enableWireless(checked)
            }
            Controls.ToolButton {
                icon.name: "view-refresh"
                Accessible.name: qsTr("Scan for networks")
                enabled: radios.wirelessEnabled && !handler.scanning
                onClicked: handler.requestScan()
            }
        }
        Repeater {
            model: NM.AppletProxyModel { sourceModel: NM.NetworkModel {} }
            delegate: Controls.ItemDelegate {
                required property var model
                Layout.fillWidth: true
                visible: radios.wirelessEnabled && model.Type === NM.Enums.Wireless && !!model.SpecificPath
                enabled: model.ConnectionState !== NM.Enums.Activating
                highlighted: model.ConnectionState === NM.Enums.Activated
                text: model.Name || model.Ssid || ""
                icon.name: model.ConnectionIcon || "network-wireless"
                onClicked: {
                    if (highlighted)
                        handler.deactivateConnection(model.ConnectionPath, model.DevicePath)
                    else if (model.Uuid)
                        handler.activateConnection(model.ConnectionPath, model.DevicePath, model.SpecificPath)
                    else
                        handler.addAndActivateConnection(model.DevicePath, model.SpecificPath)
                }
            }
        }
    }
}
