import QtQuick
import "Motion.js" as Motion

// Only subscribe to the render clock during travel. Move to the position
// predicted for presentation, using elapsed time to catch up after a stall.
FrameAnimation {
    id: clock
    property real hz: 60
    property real estimate: 0
    property real span: 0
    property real last: 0
    property real origin: 0
    property real destination: 0
    property int curve: Easing.OutCubic
    signal advanced(real value)
    signal finished()

    function travel(from, to, ms, easing) {
        stop()
        origin = from
        destination = to
        span = Motion.duration(ms, hz)
        last = 0
        curve = easing
        if (!span || from === to) {
            advanced(to)
            finished()
            return
        }
        restart()
    }

    onTriggered: {
        estimate = Motion.forecast(estimate, frameTime * 1000, hz)
        const t = Math.max(last, Math.min(1, (elapsedTime * 1000 + estimate) / span))
        last = t
        if (t >= 1) {
            stop()
            advanced(destination)
            finished()
            return
        }
        const u = 1 - t
        const eased = curve === Easing.InQuad ? t * t
                    : curve === Easing.OutQuad ? 1 - u * u : 1 - u * u * u
        advanced(origin + eased * (destination - origin))
    }
}
