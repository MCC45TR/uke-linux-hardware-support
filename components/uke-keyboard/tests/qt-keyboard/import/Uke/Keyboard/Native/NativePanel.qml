import QtQuick
import org.kde.layershell as LayerShell
QtObject {
    property int dismissals: 0
    property var navigation: []
    property var typed: []
    property var shortcuts: []
    property bool eraseAllowed: true
    property var erasures: []
    function beginShiftDrag() { return true }
    function finishShiftDrag(text) { if (text) typeText(text) }
    function beginErase() { return eraseAllowed }
    property bool allowRefresh: true
    function refreshErase() { return allowRefresh }
    function previewErase(steps) { return ["", "gün", "bir gün", "güzel bir gün"][Math.min(3, steps)] }
    function finishErase(steps, preview) { erasures = erasures.concat([[steps, preview]]); return true }
    function cancelErase() {}
    function watchKeyContacts(item) {}
    function beginKey() {}
    function vibrate(ms) {}
    function cancelKey() {}
    function typeText(text) { typed = typed.concat([text]) }
    function beginShortcut() { return true }
    function cancelShortcut() {}
    function navigateEditor(key, count) { navigation = navigation.concat([[key, count]]); return true }
    function sendShortcut(key, label, control, alt) { shortcuts = shortcuts.concat([[key, label, control, alt]]); return true }
    function setBackgroundBlur(window, width, height, radius) { return width > 0 }
    function glideSupported(locale) { return true }
    function beginGlide() { return true }
    function cancelGlide() {}
    function finishGlide(request, locale, keys, points, shift, caps) { tracePoints = points.length }
    property int tracePoints: 0
    property int restores: 0
    property int reopens: 0
    property int failuresRemaining: 0
    function restoreDockSurface() {
        restores++
        if (failuresRemaining === 0)
            return true
        failuresRemaining--
        return false
    }
    function setFloating(value) { return true }
    function openDock() { reopens++ }
    property int desktopRequests: 0
    signal plasmaLayoutChanged(string locale)
    signal plasmaPreferencesChanged()
    signal ukePreferencesChanged()
    signal navigationKey(int key, bool pressed)
    signal staticAvailableChanged(bool available)
    signal physicalMouseChanged(bool present)
    property var settingsRequests: []
    property var capabilities: []
    function openSettings(section) { settingsRequests = settingsRequests.concat([section]) }
    function settingsState(available, active, light, failed, mask, rate, speaker) {
        capabilities = [available, active, light, failed, mask, rate, speaker]
    }
    property int entryRequests: 0
    property bool padRequested: false
    function requestStatic() { entryRequests++ }
    property int expiryMinutes: 0
    function configureClipboardExpiry(minutes) { expiryMinutes = minutes }
    property bool surfaceInUse: false
    function setSurfaceInUse(active) { surfaceInUse = active }
    function configurePad(enabled) { padRequested = enabled }
    signal typingKeyboardChanged(bool attached)
    signal toolsContextChanged(bool allowed, string word)
    property string dictionaryLocale: ""
    function setDictionaryLocale(locale) { dictionaryLocale = locale }
    property bool touchSuggestions: false
    property string pressedWord
    property string chosenWord
    function setTouchSuggestions(enabled) { touchSuggestions = enabled }
    function beginToolKey(word) { pressedWord = word }
    function chooseToolText(word) { chosenWord = word }
    property int requestedSlots: 0
    function suggestWords(locale, word, limit) {
        requestedSlots = limit
        suggestionsReady(locale, word, word ? [word + "bc"] : ["sonraki", "kelime"])
    }
    signal suggestionsReady(string locale, string word, var words)
    signal floatingToggleRequested()
    signal desktopToggleRequested()
    signal desktopKeycapsChanged(var labels)
    signal mirrorTouchpadChanged(bool enabled)
    signal dockBuffersIdle()
    property int idleTrims: 0
    function reclaimIdleMemory() { ++idleTrims }
    signal dockVisibilityChanged(bool visible)
    signal dockOutputChanged(string name)
    signal workAreaChanged(int width, int height)
    property var answers: []
    function answerStatic(id, accepted) { answers = answers.concat([[id, accepted]]) }
    signal panelRefreshChanged(int mask, int hz)
    function setPanelRefresh(hz) { panelRefreshChanged(15, hz) }
    signal panelActivity()
    signal panelSleepingChanged(bool asleep)
    signal panelBrightnessChanged(int value)
    property var lights: []
    function setPanelBrightness(value) { lights = lights.concat([value]) }
    function setPanelDrawerVisible(open) {}
    signal staticOfferChanged(int id)
    signal staticOutputChanged(string name)
    signal glideContextChanged(bool allowed)
    signal glideAlternatives(int request, var words)
    signal voiceStatusChanged(int status)
    signal gamepadActiveChanged(bool active)
    signal gamepadButton(string name, bool pressed)
    signal gamepadReset()
    signal privacyContextChanged(bool automatic, bool manual)
    function setPrivateTyping(enabled) {
        privacyContextChanged(false, enabled)
        clipboardContextChanged(!enabled)
        glideContextChanged(!enabled)
        return true
    }
    signal shareTargets(int request, int revision, int token, var labels, string text)
    signal shareResult(int request, int revision, int token, bool sent)
    property var offered: []
    property var submitted: []
    function listShareTargets(r, v, t, i) { offered = [r, v, t, i] }
    function shareClipboardText(r, v, t, i) { submitted.push([r, v, t, i]) }
    property bool themeAvailable: true
    property bool symbolicPad: true
    function hasThemeIcon(name) {
        return themeAvailable && (name === "input-touchpad-symbolic" ? symbolicPad : !name.endsWith("-symbolic"))
    }
    signal terminalContextChanged(bool terminal)
    signal clipboardContextChanged(bool available)
    signal clipboardFiltered(int request, int revision, string query, var rows, var captions)
    property var filterRequest: []
    property var pasted: []
    property var pinnedRow: []
    function filterClipboard(r, v, q) { filterRequest = [r, v, q] }
    function pasteClipboard(r, v, i) { pasted = [r, v, i] }
    function pinClipboard(r, v, i) { pinnedRow = [r, v, i] }
    signal clipboardLoaded(int request, int revision, bool available, bool canClear, var pinned, var previews, bool hasImages)
    signal clipboardImages(int request, int revision, var urls, var sizes)
    property var imageRequests: []
    function previewClipboardImages(r, v) { imageRequests.push([r, v]) }
    signal clipboardPinsSaved(int request, var pins)
    signal lockClearanceChanged(int height, int clearance)
    signal sessionLockChanged(bool locked)
    signal recoverLockDock()
    signal blurCapabilityChanged(bool capable)
    function dictationInstalled() { return false }
    function setKeyboardNavigation(active, selection) {}
    function bindEditor(panel, editor) { return true }
    // Offscreen tests have no compositor to position the overlay. Supply
    // the same margins type as the native bridge from the unmodified dock.
    property var emptyMargins
    function attach(panel, docked) {
        emptyMargins = panel.LayerShell.Window.margins
        return true
    }
    property int focusSerial: 0
    property int slideSerial: -1
    property int slideOffset: 0
    property int slideWidth: 0
    property int slideHeight: 0
    function setSlideRegion(width, height, offset) {
        slideOffset = offset
        slideWidth = width
        slideHeight = height - offset
    }
    function beginSlide() { slideSerial = focusSerial }
    function finishSlide() { if (slideSerial === focusSerial) dismissDock() }
    function dismissDock() { dismissals++ }
    function requestDesktopMode() { desktopRequests++ }
    function cancelVoice() {}
    property int normalRequests: 0
    function normalKeyboard() { normalRequests++ }
    function unmapPanel() {}
    function isDesktop() { return true }
    property var question: null
    property bool allowScreen: false
    function attachStaticOutput(window, name) {
        question = window
        return allowScreen && name === "DSI-1" ? window.screen : null
    }
    property int moveCommits: 0
    function commitFloatingPosition(window) { moveCommits++ }
    property QtObject testOutput: QtObject { property real refreshRate: 60 }
    function outputForWindow(window) { return window ? testOutput : null }
    function floatingScreen() { return null }
    function floatingMargins(x, y) { return emptyMargins }
    function closeClipboard(x) {}
    function readClipboard(x, pins) { return true }
    function setDesktopInput(value) { return true }
    function cancelDesktopTouch() {}
}
