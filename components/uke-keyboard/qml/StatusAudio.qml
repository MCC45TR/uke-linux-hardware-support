pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.plasma.private.volume as PA

Controls.ToolButton {
    id: audio
    objectName: "keyboard-status-audio"
    focusPolicy: Qt.NoFocus
    Accessible.name: qsTr("Sound")
    readonly property var output: PA.PreferredDevice.sink
    icon.name: output ? PA.AudioIcon.forVolume(output.volume, output.muted, "audio-volume") : "audio-volume-muted"
    property Component details: ColumnLayout {
        DeviceList { title: qsTr("Output"); devices: PA.SinkModel {} }
        DeviceList { title: qsTr("Input"); devices: PA.SourceModel {} }
    }
    component DeviceList: ColumnLayout {
        id: list
        required property string title
        required property var devices
        Layout.fillWidth: true
        Controls.Label { text: list.title; font.bold: true }
        Repeater {
            model: list.devices
            delegate: ColumnLayout {
                id: entry
                required property var model
                readonly property var device: model.PulseObject
                Layout.fillWidth: true
                Controls.RadioButton {
                    Layout.fillWidth: true
                    text: entry.device?.description || entry.device?.name || ""
                    checked: entry.device?.default ?? false
                    onClicked: if (entry.device) entry.device.default = true
                }
                RowLayout {
                    Controls.ToolButton {
                        icon.name: entry.device?.muted ? "audio-volume-muted" : "audio-volume-high"
                        Accessible.name: qsTr("Mute")
                        onClicked: if (entry.device) entry.device.muted = !entry.device.muted
                    }
                    Controls.Slider {
                        Layout.fillWidth: true
                        Accessible.name: list.title
                        enabled: !!entry.device?.volumeWritable
                        // PulseAudio's PA_VOLUME_NORM is unity gain.
                        to: 65536
                        value: entry.device?.volume ?? 0
                        onMoved: entry.device.volume = Math.round(value)
                    }
                    Controls.Label { text: qsTr("%1%").arg(Math.round((entry.device?.volume ?? 0) * 100 / 65536)) }
                }
            }
        }
    }
}
