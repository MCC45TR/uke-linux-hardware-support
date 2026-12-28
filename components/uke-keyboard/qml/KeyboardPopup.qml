pragma ComponentBehavior: Bound
import QtQuick
import "Motion.js" as Motion
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Controls.Popup {
    id: popup
    readonly property int fadeDuration: Motion.duration(Kirigami.Units.shortDuration, parent?.Window.window?.motionRate)

    function placeAt(anchor) {
        const point = anchor ? anchor.mapToItem(parent, anchor.width / 2, 0)
                             : Qt.point(parent.width / 2, parent.height)
        const margin = Kirigami.Units.smallSpacing
        x = Math.max(margin, Math.min(parent.width - width - margin, point.x - width / 2))
        y = Math.max(margin, Math.min(parent.height - height - margin, point.y - height - margin))
    }

    popupType: Controls.Popup.Item
    focus: false
    modal: true
    padding: Kirigami.Units.smallSpacing
    closePolicy: Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutside
    Kirigami.Theme.inherit: false
    Kirigami.Theme.colorSet: Kirigami.Theme.Window

    background: Kirigami.ShadowedRectangle {
        color: Kirigami.Theme.backgroundColor
        radius: Kirigami.Units.cornerRadius
        border.width: 1
        border.color: Qt.alpha(Kirigami.Theme.textColor, 0.20)
        shadow.size: 12
        shadow.yOffset: 2
        shadow.color: Qt.rgba(0, 0, 0, 0.32)
    }

    enter: Transition {
        ParallelAnimation {
            NumberAnimation { property: "opacity"; from: 0; to: 1; duration: popup.fadeDuration }
            NumberAnimation { property: "scale"; from: 0.97; to: 1; duration: popup.fadeDuration; easing.type: Easing.OutCubic }
        }
    }
    exit: Transition {
        NumberAnimation { property: "opacity"; from: 1; to: 0; duration: popup.fadeDuration }
    }
}
