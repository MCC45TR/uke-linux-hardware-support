.pragma library

// Keep the provider and standalone settings app on the same defaults and ranges.
function appearance(read) {
    const values = {}
    const rate = Number(read("staticRefresh", 60))
    values.staticRefresh = [30, 48, 60, 90].includes(rate) ? rate : 60
    const toggles = {
        verticalSpaceCursor: false, swipeToErase: true,
        touchCorrection: true, sarGrip: true, padWithKeyboard: false, shrinkWithMouse: true,
        staticProtection: true, staticSound: false, showMedia: false, mediaButtons: true,
        mediaTitle: true, mediaSeek: true, lockPin: false, showWordSuggestions: false,
        keyPreview: false, slideToHide: true, blurBackground: false, showArrows: false,
        showTab: false, showModifiers: false, showNumbers: false, showHomeEnd: false,
        showAlternativeHints: false, emojiKey: false, tabletLayout: false, staticTouch: true,
        staticAutomatic: false, showIndicators: false, statusWifi: true,
        statusBluetooth: true, statusAudio: true
    }
    for (const name in toggles) {
        const value = read(name, toggles[name])
        values[name] = value === true || value === "true"
    }
    for (const [name, fallback, min, max] of [["staticVolume", 35, 0, 100], ["staticTheme", 0, 0, 2], ["dockPercent", 30, 20, 50],
            ["floatPercent", 40, 30, 65], ["staticPercent", 55, 40, 70], ["staticLetterSize", 0, 0, 2], ["staticBrightness", 0, 0, 100]]) {
        const value = Number(read(name, fallback))
        values[name] = Number.isFinite(value) ? Math.max(min, Math.min(max, Math.round(value))) : fallback
    }
    for (const name of ["backgroundOpacity", "keyOpacity"]) {
        const fallback = name === "keyOpacity" ? 20 : 70
        const value = Number(read(name, fallback))
        values[name] = Number.isFinite(value) ? Math.max(10, Math.min(100, Math.round(value / 10) * 10)) : fallback
    }
    return values
}

function desktop(saved) {
    const values = { ansi: false, numberPad: false, functionRow: true, navigation: true,
        modifiers: true, typingGuard: true, naturalScrolling: false, dragLock: false,
        edgeMotion: true, sideControls: true, fitSideControls: false, padAbove: false,
        leftButton: true, middleButton: false, rightButton: true }
    for (const key in values) {
        const value = saved[key] ?? values[key]
        values[key] = value === true || value === "true"
    }
    values.actionSlots = String(saved.actionSlots ?? "")
    for (const [key, fallback, max] of [["pointerSpeed", 1, 3], ["touchpadWidth", 0.56, 1]]) {
        const value = Number(saved[key] ?? fallback)
        values[key] = Number.isFinite(value) ? Math.max(0.4, Math.min(max, value)) : fallback
    }
    return values
}
