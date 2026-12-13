pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Controls.Control {
    id: group
    required property var preferences
    required property Item surface
    property var selected: null
    padding: 2
    background: Rectangle {
        radius: Math.min(height/3, Kirigami.Units.cornerRadius * 1.5)
        color: Qt.alpha(group.palette.buttonText, 0.08)
        border.width: 1
        border.color: Qt.alpha(group.palette.buttonText, 0.14)
    }
    onVisibleChanged: if (!visible) dropdown.close()
    contentItem: RowLayout {
        spacing: 0
        readonly property var selected: group.selected
        Repeater {
            model: ["Wifi", "Bluetooth", "Audio"]
            delegate: Loader {
                id: button
                required property string modelData
                active: group.visible && group.preferences["status" + modelData]
                source: active ? "Status" + modelData + ".qml" : ""
                visible: status === Loader.Ready
                onLoaded: item.clicked.connect(() => {
                    if (dropdown.visible && group.selected === item) {
                        dropdown.close()
                        return
                    }
                    group.selected = item
                    dropdown.open()
                })
                onActiveChanged: if (!active && group.selected === item) dropdown.close()
            }
        }
    }
    Controls.Popup {
        id: dropdown
        parent: group.surface
        objectName: "keyboard-indicator-popup"
        popupType: Controls.Popup.Item
        focus: false
        modal: true
        padding: Kirigami.Units.smallSpacing
        width: Math.min(360, parent.width - 8)
        readonly property point anchor: group.selected
            ? group.selected.mapToItem(parent, group.selected.width/2, group.selected.height) : Qt.point(0, 0)
        x: Math.max(4, Math.min(parent.width - width - 4, anchor.x - width/2))
        y: Math.max(4, Math.min(anchor.y + 5, parent.height - height - 4))
        height: Math.min(parent.height * 0.82, Math.max(70, details.implicitHeight + 2 * padding))
        closePolicy: Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutside
        onClosed: group.selected = null
        contentItem: Controls.ScrollView {
            clip: true
            contentWidth: availableWidth
            Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff
            Loader {
                id: details
                width: dropdown.availableWidth
                sourceComponent: dropdown.visible && group.selected ? group.selected.details : null
            }
        }
        background: Kirigami.ShadowedRectangle {
            color: Kirigami.Theme.backgroundColor
            radius: Kirigami.Units.cornerRadius
            border.width: 1
            border.color: Kirigami.Theme.disabledTextColor
            shadow.size: 8
            shadow.color: Qt.rgba(0,0,0,0.22)
        }
    }
}
