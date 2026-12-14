// SPDX-License-Identifier: MIT
import QtQuick

Item {
    id: flight
    required property var client
    required property var from
    required property var to
    required property bool parking
    required property int duration
    required property int curve
    required property real cornerRadius
    required property point origin
    required property bool targetVisible
    property real progress: 0
    property double deadline: Date.now() + duration
    signal finished()

    readonly property var corners: {
        // A quadratic arc bends toward the screen edge. The same path runs
        // in reverse when restoring, and all four corners share its offset.
        const dx = to[0].x - from[0].x
        const dy = to[0].y - from[0].y
        const length = Math.hypot(dx, dy)
        const bow = length > 0 ? Math.min(74, length * 0.16) / length : 0
        const offset = (parking ? 1 : -1) * bow * 4 * progress * (1 - progress)
        return from.map((p, i) => Qt.point(
            p.x + (to[i].x - p.x) * progress - dy * offset,
            p.y + (to[i].y - p.y) * progress + dx * offset))
    }

    // Map a unit square to the four corners without flattening either edge.
    function projection(points) {
        const [a, b, c, d] = points
        const dx1 = b.x - c.x
        const dx2 = d.x - c.x
        const dy1 = b.y - c.y
        const dy2 = d.y - c.y
        const tx = a.x - b.x + c.x - d.x
        const ty = a.y - b.y + c.y - d.y
        const determinant = dx1 * dy2 - dx2 * dy1
        const gx = determinant ? (tx * dy2 - dx2 * ty) / determinant : 0
        const gy = determinant ? (dx1 * ty - tx * dy1) / determinant : 0
        const sx = Math.max(1, preview.width)
        const sy = Math.max(1, preview.height)
        return Qt.matrix4x4((b.x - a.x + (b.x - origin.x) * gx) / sx,
                            (d.x - a.x + (d.x - origin.x) * gy) / sy, 0, a.x - origin.x,
                            (b.y - a.y + (b.y - origin.y) * gx) / sx,
                            (d.y - a.y + (d.y - origin.y) * gy) / sy, 0, a.y - origin.y,
                            0, 0, 1, 0, gx / sx, gy / sy, 0, 1)
    }

    StagedThumbnail {
        id: preview
        client: flight.client && !flight.client.deleted ? flight.client : null
        width: Math.max(1, flight.client?.width ?? 1)
        height: Math.max(1, flight.client?.height ?? 1)
        cornerRadius: flight.cornerRadius * (flight.parking ? flight.progress : 1 - flight.progress) *
            width / Math.max(1, Math.hypot(flight.corners[1].x - flight.corners[0].x,
                                          flight.corners[1].y - flight.corners[0].y))
        opacity: flight.parking && !flight.targetVisible ?
            Math.min(1, (1 - flight.progress) * 6) : 1
        transform: Matrix4x4 { matrix: flight.projection(flight.corners) }
    }

    Connections {
        target: flight.client
        function onFrameGeometryChanged() {
            if (flight.parking || !motion.running || !flight.client || flight.client.deleted) return
            const rect = flight.client.frameGeometry
            const end = [Qt.point(rect.x, rect.y), Qt.point(rect.x + rect.width, rect.y),
                Qt.point(rect.x + rect.width, rect.y + rect.height), Qt.point(rect.x, rect.y + rect.height)]
            if (end.every((p, i) => p.x === flight.to[i].x && p.y === flight.to[i].y)) return
            const current = flight.corners
            motion.stop()
            flight.from = current
            flight.to = end
            motion.duration = Math.max(1, flight.deadline - Date.now())
            motion.restart()
        }
    }

    NumberAnimation {
        id: motion
        target: flight
        property: "progress"
        from: 0
        to: 1
        duration: flight.duration
        easing.type: flight.curve
        running: true
        onFinished: flight.finished()
    }
}
