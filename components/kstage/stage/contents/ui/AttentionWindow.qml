// SPDX-License-Identifier: MIT
import QtQuick

Window {
    id: outline
    required property var client
    required property var controller
    readonly property rect frame: client && !client.deleted ?
        Qt.rect(client.x, client.y, client.width, client.height) : Qt.rect(0, 0, 0, 0)
    property bool hiddenByDesktop: false
    readonly property bool onDesktop: client && !client.deleted && !client.minimized &&
        !client.hidden && !hiddenByDesktop && controller.windowOnWorkspace(client) && !controller.overviewScreen
    Component.onCompleted: hiddenByDesktop = controller.hiddenByDesktop(client)
    Connections {
        target: outline.client
        function onHiddenByShowDesktopChanged() {
            outline.hiddenByDesktop = outline.controller.hiddenByDesktop(outline.client)
        }
    }
    readonly property var segments: {
        if (!onDesktop || width < 4 || height < 4) return []
        const line = pulse.lineWidth
        let parts = [
            Qt.rect(x, y, width, line),
            Qt.rect(x, y + height - line, width, line),
            Qt.rect(x, y + line, line, height - 2 * line),
            Qt.rect(x + width - line, y + line, line, height - 2 * line)
        ]
        // Draw only the sections not obscured by a higher window.
        for (const above of controller.attentionClients.concat(controller.panels, controller.popups)) {
            if (!above || above === client || above.deleted || above.minimized || above.hidden ||
                above.stackingOrder <= client.stackingOrder || !controller.windowOnWorkspace(above)) continue
            const rect = above.frameGeometry
            const remaining = []
            for (const part of parts) remaining.push(...subtract(part, rect))
            parts = remaining
            if (!parts.length) break
        }
        return parts
    }

    function subtract(rect, cover) {
        const x1 = Math.max(rect.x, cover.x)
        const y1 = Math.max(rect.y, cover.y)
        const right = rect.x + rect.width
        const bottom = rect.y + rect.height
        const x2 = Math.min(right, cover.x + cover.width)
        const y2 = Math.min(bottom, cover.y + cover.height)
        if (x1 >= x2 || y1 >= y2) return [rect]
        return [
            Qt.rect(rect.x, rect.y, rect.width, y1 - rect.y),
            Qt.rect(rect.x, y2, rect.width, bottom - y2),
            Qt.rect(rect.x, y1, x1 - rect.x, y2 - y1),
            Qt.rect(x2, y1, right - x2, y2 - y1)
        ].filter(part => part.width > 0 && part.height > 0)
    }

    flags: Qt.BypassWindowManagerHint | Qt.FramelessWindowHint | Qt.WindowDoesNotAcceptFocus |
        Qt.WindowTransparentForInput
    color: "transparent"
    visible: segments.length > 0
    x: Math.round(frame.x)
    y: Math.round(frame.y)
    width: Math.max(0, Math.round(frame.x + frame.width) - x)
    height: Math.max(0, Math.round(frame.y + frame.height) - y)

    AttentionPulse {
        id: pulse
        anchors.fill: parent
        controller: outline.controller
        requested: outline.visible
        Repeater {
            model: outline.segments
            delegate: Rectangle {
                required property rect modelData
                x: modelData.x - outline.x
                y: modelData.y - outline.y
                width: modelData.width
                height: modelData.height
                color: pulse.accent
            }
        }
    }
}
