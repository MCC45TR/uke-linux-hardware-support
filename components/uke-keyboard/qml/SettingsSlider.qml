pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

ColumnLayout {
    id: range
    required property string label
    required property int low
    required property int high
    required property int current
    property int step: 1
    readonly property int preview: Math.round(slider.valueAt(slider.position))
    property string displayText: qsTr("%1%").arg(preview)
    signal applied(int number)
    Layout.fillWidth: true
    Layout.leftMargin: Kirigami.Units.smallSpacing
    Layout.rightMargin: Kirigami.Units.smallSpacing
    spacing: Kirigami.Units.smallSpacing
    RowLayout {
        Controls.Label { Layout.fillWidth: true; text: range.label; wrapMode: Text.Wrap }
        Controls.Label { text: range.displayText }
    }
    Controls.Slider {
        id: slider
        objectName: range.objectName + "-slider"
        Layout.fillWidth: true
        Layout.minimumHeight: Kirigami.Units.gridUnit * 1.8
        Accessible.name: range.label
        from: range.low
        to: range.high
        stepSize: range.step
        snapMode: Controls.Slider.SnapAlways
        live: false
        value: range.current
        onMoved: if (!pressed && Math.round(value) !== range.current)
            range.applied(Math.round(value))
        onPressedChanged: if (!pressed) Qt.callLater(() => {
            if (Math.round(value) !== range.current)
                range.applied(Math.round(value))
        })
    }
}
