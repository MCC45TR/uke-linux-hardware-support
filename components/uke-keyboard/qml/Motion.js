.pragma library

// Qt Quick drives each animation from the window frame clock. Round the
// requested travel time to whole frames, keeping disabled animations instant.
function duration(ms, refreshRate) {
    if (!(ms > 0))
        return 0
    const hz = Number.isFinite(refreshRate) && refreshRate > 0 ? refreshRate : 60
    const frames = Math.max(1, Math.round(ms * hz / 1000))
    return Math.max(1, Math.round(frames * 1000 / hz))
}
