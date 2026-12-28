.pragma library

function rate(hz) {
    return Number.isFinite(hz) && hz > 0 ? hz : 60
}

// Qt Quick drives each animation from the window frame clock. Round the
// requested travel time to whole frames, keeping disabled animations instant.
function duration(ms, refreshRate) {
    if (!(ms > 0))
        return 0
    const hz = rate(refreshRate)
    const frames = Math.max(1, Math.round(ms * hz / 1000))
    return Math.max(1, Math.round(frames * 1000 / hz))
}

// Estimate the next presentation interval from Qt's frame clock. Ignore
// stalls and normalize skipped refreshes before updating the estimate.
function period(hz) {
    return Number.isFinite(hz) && hz >= 20 && hz <= 500 ? 1000 / hz : 1000 / 60
}

function forecast(previous, interval, hz) {
    const nominal = period(hz)
    if (!(previous >= nominal * 0.7 && previous <= nominal * 1.3))
        previous = nominal
    if (!Number.isFinite(interval) || interval < nominal * 0.6 || interval > nominal * 4)
        return previous
    const measured = interval / Math.max(1, Math.round(interval / nominal))
    return 0.75 * previous + 0.25 * Math.min(1.25 * nominal, Math.max(0.75 * nominal, measured))
}
