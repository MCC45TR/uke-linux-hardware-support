pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Controls.SwitchDelegate {
    id: toggle
    Layout.fillWidth: true
    Layout.minimumWidth: 0
    Layout.minimumHeight: 2.3 * Kirigami.Units.gridUnit
    contentItem: Controls.Label {
        text: toggle.text
        wrapMode: Text.Wrap
        verticalAlignment: Text.AlignVCenter
        rightPadding: !toggle.mirrored ? toggle.indicator.width + toggle.spacing : 0
        leftPadding: toggle.mirrored ? toggle.indicator.width + toggle.spacing : 0
    }
}
