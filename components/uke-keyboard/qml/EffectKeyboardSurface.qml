// SPDX-License-Identifier: GPL-2.0-or-later
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Effects
import org.kde.kwin as KWin

Item {
    id: surface
    required property var bridge
    required property var windowId

    property Item sceneRoot
    property bool blurEnabled: false

    // A thumbnail has no Wayland blur region of its own. Sample the live
    // workspace scene only, never the keyboard or its parent container.
    Loader {
        anchors.fill: parent
        active: surface.blurEnabled && surface.sceneRoot && surface.sceneRoot !== surface.parent
        sourceComponent: Item {
            ShaderEffectSource {
                id: background
                anchors.fill: parent
                sourceItem: surface.sceneRoot
                sourceRect: Qt.rect(surface.x, surface.y, surface.width, surface.height)
                live: true
                visible: false
            }
            MultiEffect {
                anchors.fill: parent
                source: background
                autoPaddingEnabled: false
                blurEnabled: true
                blurMax: 32
                blur: 0.85
            }
        }
    }

    KWin.WindowThumbnail {
        anchors.fill: parent
        wId: surface.windowId
    }

    MultiPointTouchArea {
        anchors.fill: parent
        mouseEnabled: true
        minimumTouchPoints: 1
        maximumTouchPoints: 8
        onPressed: points => {
            for (const point of points)
                surface.bridge.press(point.pointId, point.x, point.y)
        }
        onUpdated: points => {
            for (const point of points)
                surface.bridge.move(point.pointId, point.x, point.y)
        }
        onReleased: points => {
            for (const point of points)
                surface.bridge.release(point.pointId)
        }
        onCanceled: surface.bridge.cancel()
    }
}
