// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Effects
import org.kde.kwin as WM

WM.WindowThumbnail {
    id: preview
    property real cornerRadius: 0
    readonly property bool rounded: cornerRadius > 0 && width > 1 && height > 1

    layer.enabled: rounded
    layer.effect: MultiEffect {
        autoPaddingEnabled: false
        maskEnabled: true
        maskSource: shape.item
    }
    Loader {
        id: shape
        active: preview.rounded
        sourceComponent: Rectangle {
            width: preview.width
            height: preview.height
            radius: Math.min(preview.cornerRadius, width / 2, height / 2)
            antialiasing: true
            visible: false
            layer.enabled: true
        }
    }
}
