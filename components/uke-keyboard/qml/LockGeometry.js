.pragma library

// Reserve space below the greeter's cursor for its frame and focus halo.
// Before the compositor publishes a usable rectangle, allow for Breeze's
// centered layout, avatar, login field and error notification.
function height(output, measuredOutput, clearance) {
    const fallback = Math.floor(output / 2) - 118
    const measured = Math.abs(measuredOutput - output) <= 1 && clearance > 0
    const room = measured ? clearance : fallback
    const preferred = Math.round(output * 0.28)
    return Math.max(1, Math.min(preferred, Math.max(measured ? 1 : 80, room)))
}
