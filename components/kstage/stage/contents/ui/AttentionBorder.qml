// SPDX-License-Identifier: MIT
import QtQuick

AttentionPulse {
    id: outline
    property real radius: 4
    Rectangle {
        anchors.fill: parent
        color: "transparent"
        border.color: outline.accent
        border.width: outline.lineWidth
        radius: outline.radius
    }
}
