// SPDX-License-Identifier: MIT
import QtQuick
import org.kde.kirigami as Kirigami

Item {
    id: pulse
    required property var controller
    required property bool requested
    readonly property color accent: Kirigami.Theme.highlightColor
    readonly property int lineWidth: 2
    Kirigami.Theme.colorSet: Kirigami.Theme.Window

    visible: requested
    SequentialAnimation on opacity {
        running: pulse.visible && pulse.controller.effectiveDuration > 0
        loops: 3
        NumberAnimation {
            from: 1
            to: 0.2
            duration: 550
            easing.type: pulse.controller.motionCurve
        }
        NumberAnimation {
            from: 0.2
            to: 1
            duration: 550
            easing.type: pulse.controller.motionCurve
        }
        onStopped: pulse.opacity = 1
    }
}
