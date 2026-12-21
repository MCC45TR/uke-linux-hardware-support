// SPDX-License-Identifier: MIT
import QtQuick
import org.kde.kirigami as Kirigami

// PageRow tracks the background color during a slide. Keep the paint
// rectangle private because its gradient has no change notification.
Item {
    id: surface
    property bool form: true
    readonly property color color: form
        ? Kirigami.ColorUtils.linearInterpolation(Kirigami.Theme.backgroundColor, fill.Kirigami.Theme.backgroundColor, 0.5)
        : Kirigami.Theme.backgroundColor

    Rectangle {
        id: fill
        anchors.fill: parent
        Kirigami.Theme.inherit: false
        Kirigami.Theme.colorSet: Kirigami.Theme.View
        color: surface.color
    }
}
