import QtQuick
import "../../qml" as Uke
import QtQuick.VirtualKeyboard
import QtQuick.VirtualKeyboard.Settings
import QtTest

Item {
    Uke.KeyboardPanel {
        id: panel
        flags: Qt.Window
        visible: true
        keyboardKnown: true
        sessionLocked: false
        requestedLocale: "tr_TR"
    }
    TestCase {
        name: "NormalKeyboard"
        when: windowShown
        property var keys: []
        function findKeys(item) {
            if (typeof item.keyType === "number") {
                keys.push(item)
                return
            }
            for (const child of item.children)
                findKeys(child)
        }
        function initTestCase() {
            // Without an organization QtCore.Settings puts both floating
            // layouts in the same group when qmltestrunner reopens them.
            Qt.application.organization = "UkeKeyboardTests"
        }
        function init() {
            // Most cases drive an unpresented panel without KWin.
            panel.slideToHide = false
            findChild(panel.contentItem, "keyboard-slide").reset()
            panel.keyPreview = false
            panel.showAlternativeHints = false
            panel.showArrows = false
            panel.showModifiers = false
            panel.showNumbers = false
            panel.blurBackground = false
        }
        function openKeyboard() {
            VirtualKeyboardSettings.activeLocales = ["tr_TR", "en_US"]
            panel.requestActivate()
            Qt.inputMethod.show()
            tryCompare(panel.inputPanel, "active", true)
            tryVerify(() => !!panel.inputPanel.keyboard.keyboardLayoutLoader.item)
            keys = []
            findKeys(panel.inputPanel.keyboard.keyboardLayoutLoader.item)
        }
        SignalSpy {
            id: taps
            target: InputContext.inputEngine
            signalName: "virtualKeyClicked"
        }

        function test_defaultAppearance() {
            panel.reloadAppearance()
            verify(panel.slideToHide)
            verify(!panel.keyPreview)
            verify(!panel.showWordSuggestions)
            verify(!panel.showAlternativeHints)
            verify(panel.plasmaPreferences.diacriticsPopupEnabled)
            for (const percent of [20, 30, 42, 50]) {
                compare(panel.dockSize(1280, 854, percent), Math.round(854 * percent / 100))
                compare(panel.dockSize(854, 1280, percent), panel.dockSize(1280, 854, percent))
            }
        }

        function test_symbolFirstFrame() {
            panel.showNumbers = true
            openKeyboard()
            const kb = panel.inputPanel.keyboard
            panel.clipboardAvailable = true
            const clipboard = findChild(panel.contentItem, "open-keyboard-clipboard")
            const frames = []
            function geometry() {
                const layout = kb.keyboardLayoutLoader.item?.item
                if (!layout || !kb.symbolMode)
                    return
                frames.push(Array.from(layout.children, row => [row.x, row.y, row.width, row.height,
                    ...Array.from(row.children, k => [k.x, k.y, k.width, k.height])]))
            }
            panel.frameSwapped.connect(geometry)
            try {
                kb.symbolMode = true
                verify(clipboard.visible && clipboard.width > 0, "Reserve the clipboard slot synchronously")
                tryVerify(() => frames.length > 0)
                wait(100)
                geometry()
                compare(frames[0], frames[frames.length - 1])
            } finally {
                panel.frameSwapped.disconnect(geometry)
                kb.symbolMode = false
                panel.clipboardAvailable = false
            }
        }

        function test_symbolDigitsOnce() {
            openKeyboard()
            const kb = panel.inputPanel.keyboard
            panel.showNumbers = true
            try {
                for (let i = 0; i < 3; ++i) {
                    kb.symbolMode = true
                    tryCompare(kb, "layoutType", "symbols")
                    tryVerify(() => !!kb.keyboardLayoutLoader.item?.item)
                    const layout = kb.keyboardLayoutLoader.item.item
                    const top = layout.children[0]
                    compare(Array.from(top.children, k => k.text).join(""), "1234567890")
                    tryCompare(top, "visible", false)
                    verify(!!findChild(panel.contentItem, "normal-number-2"))
                    tryCompare(layout.children[1], "y", 0)
                    panel.showNumbers = false
                    tryCompare(top, "visible", true)
                    tryVerify(() => !findChild(panel.contentItem, "normal-number-row"))
                    kb.symbolMode = false
                    panel.showNumbers = true
                    tryCompare(kb, "layoutType", "main")
                }
            } finally {
                kb.symbolMode = false
                panel.showNumbers = false
            }
        }

        function test_optional_surfaces() {
            openKeyboard()
            const bridge = panel.nativeBridge
            const pad = findChild(panel.contentItem, "mirror-pad-loader")
            const nav = findChild(panel.contentItem, "gamepad-loader")
            const drawer = findChild(panel.contentItem, "clipboard-loader")
            try {
                for (let i = 0; i < 2; ++i) {
                    for (const loader of [pad, nav, drawer]) {
                        compare(loader.item, null)
                        compare(loader.source.toString(), "")
                        compare(loader.sourceComponent, null)
                    }
                    bridge.mirrorTouchpadChanged(true)
                    verify(!!findChild(pad.item, "pc-touchpad"))
                    bridge.mirrorTouchpadChanged(false)
                    bridge.gamepadActiveChanged(true)
                    compare(nav.item.inputPanel, panel.inputPanel)
                    bridge.clipboardContextChanged(true)
                    panel.showClipboard()
                    tryVerify(() => !!drawer.item?.opened)
                    compare(nav.item.clipboardPicker, drawer.item)
                    drawer.item.close()
                    tryCompare(nav.item, "clipboardPicker", null)
                    bridge.gamepadActiveChanged(false)
                }
            } finally {
                bridge.mirrorTouchpadChanged(false)
                bridge.clipboardContextChanged(false)
                bridge.gamepadActiveChanged(false)
            }
        }

        function test_deferredTools() {
            panel.showAlternativeHints = true
            compare(panel.modeMenu, null)
            compare(panel.emojiMenu, null)
            compare(panel.clipboardMenu, null)
            compare(panel.toolsBar, null)
            panel.nativeBridge.typingKeyboardChanged(true)
            compare(panel.toolsBar, null)
            panel.nativeBridge.toolsContextChanged(true, "")
            tryVerify(() => !!panel.toolsBar)
            verify(panel.height >= 40)
            panel.toolsBar.emojiOpen = true
            panel.nativeBridge.toolsContextChanged(false, "")
            tryCompare(panel, "toolsBar", null)
            panel.nativeBridge.typingKeyboardChanged(false)
            tryVerify(() => panel.height > 40)
            panel.nativeBridge.toolsContextChanged(true, "a")
            panel.nativeBridge.typingKeyboardChanged(true)
            tryVerify(() => !!panel.toolsBar)
            compare(panel.toolsBar.suggestions[0], "abc")
            panel.nativeBridge.typingKeyboardChanged(false)
            panel.nativeBridge.toolsContextChanged(false, "")
            tryCompare(panel, "toolsBar", null)
            openKeyboard()
            tryCompare(keys.find(k => k.text === "q"), "smallText", "@")
        }

        function test_twoThumbs() {
            openKeyboard()
            const a = keys.find(k => k.text === "a")
            const l = keys.find(k => k.text === "l")
            const input = touchEvent(a)
            for (const rightFirst of [true, false]) {
                for (const simultaneous of [false, true]) {
                    taps.clear()
                    input.press(0, a, a.width/2, a.height/2)
                    if (!simultaneous)
                        input.commit().stationary(0)
                    input.press(1, l, l.width/2, l.height/2).commit()
                    wait(20)
                    if (rightFirst) {
                        input.stationary(0).release(1, l, l.width/2, l.height/2).commit()
                        input.release(0, a, a.width/2, a.height/2).commit()
                    } else {
                        input.release(0, a, a.width/2, a.height/2).stationary(1).commit()
                        wait(15)
                        input.release(1, l, l.width/2, l.height/2).commit()
                    }
                    tryCompare(taps, "count", 2, 450)
                    compare(taps.signalArguments.map(tap => tap[0]), [Qt.Key_A, Qt.Key_L])
                    tryVerify(() => !panel.inputPanel.keyboard.activeKey)
                }
            }
        }

        function test_focusExit() {
            openKeyboard()
            const slide = findChild(panel.contentItem, "keyboard-slide")
            const before = panel.nativeBridge.dismissals
            for (const gesture of [false, true]) {
                panel.slideToHide = gesture
                panel.nativeBridge.dockVisibilityChanged(true)
                tryCompare(slide, "displacement", 0)
                panel.nativeBridge.dockVisibilityChanged(false)
                verify(slide.moving)
                verify(!panel.nativeBridge.surfaceInUse)
                tryVerify(() => slide.displacement > 0 && slide.displacement < 1)
                panel.nativeBridge.dockVisibilityChanged(true)
                tryCompare(slide, "displacement", 0)
                panel.nativeBridge.dockVisibilityChanged(false)
                tryCompare(slide, "displacement", 1)
                compare(panel.nativeBridge.dismissals, before)
            }
        }

        function test_slide() {
            openKeyboard()
            const slide = findChild(panel.contentItem, "keyboard-slide")
            const grip = findChild(panel.contentItem, "keyboard-slide-grip")
            const before = panel.nativeBridge.dismissals
            const dockHeight = panel.height
            panel.slideToHide = true
            slide.reset(1)
            compare(slide.displacement, 1)
            compare(panel.nativeBridge.slideHeight, 1)
            panel.nativeBridge.dockVisibilityChanged(true)
            verify(panel.nativeBridge.surfaceInUse)
            verify(grip.visible)
            verify(slide.displacement > 0)
            tryCompare(slide, "displacement", 0)
            compare(panel.height, dockHeight)
            const finger = touchEvent(grip)
            const x = Math.round(grip.width / 2)
            const y = Math.round(grip.height / 2)
            slide.displacement = 0.12
            slide.settle(0)
            finger.press(0, grip, x, y).commit()
            verify(slide.dragging)
            finger.release(0, grip, x, y).commit()
            tryVerify(() => !slide.moving)
            compare(slide.displacement, 0)
            finger.press(0, grip, x, y).commit()
            finger.move(0, panel.contentItem, x, y + dockHeight * 0.22).commit()
            tryVerify(() => slide.displacement > 0.1 && slide.displacement < 0.3)
            compare(panel.nativeBridge.slideOffset, slide.y)
            compare(panel.nativeBridge.slideHeight, dockHeight - slide.y)
            compare(panel.nativeBridge.slideWidth, panel.width)
            compare(panel.height, dockHeight)
            finger.release(0, panel.contentItem, x, y + dockHeight * 0.22).commit()
            tryCompare(slide, "displacement", 0)
            compare(panel.nativeBridge.slideOffset, 0)
            compare(panel.nativeBridge.dismissals, before)
            finger.press(0, grip, x, y).commit()
            finger.move(0, panel.contentItem, x, y + dockHeight * 0.6).commit()
            finger.release(0, panel.contentItem, x, y + dockHeight * 0.6).commit()
            tryCompare(panel.nativeBridge, "dismissals", before + 1)
            compare(slide.displacement, 1)
            compare(panel.nativeBridge.slideHeight, 1)
            panel.nativeBridge.dockVisibilityChanged(false)
            verify(!panel.nativeBridge.surfaceInUse)
            wait(60)
            compare(slide.y, dockHeight)
            compare(panel.nativeBridge.slideHeight, 1)
            panel.nativeBridge.dockVisibilityChanged(true)
            tryCompare(slide, "displacement", 0)
            panel.hideKeyboard()
            panel.nativeBridge.focusSerial++
            tryCompare(slide, "displacement", 1)
            tryCompare(slide, "displacement", 0)
            compare(panel.nativeBridge.dismissals, before + 1)
            panel.hideKeyboard()
            panel.hideKeyboard()
            tryCompare(panel.nativeBridge, "dismissals", before + 2)
            panel.nativeBridge.dockVisibilityChanged(false)
            panel.nativeBridge.dockVisibilityChanged(true)
            panel.sessionLocked = true
            compare(panel.nativeBridge.slideOffset, 0)
            verify(grip.visible)
            compare(slide.displacement, 0)
            panel.sessionLocked = false
            panel.typingKeyboard = true
            verify(!grip.visible)
            panel.typingKeyboard = false
            panel.nativeBridge.dockVisibilityChanged(false)
            panel.slideToHide = false
            verify(!grip.visible)
        }

        function test_lockTransition() {
            openKeyboard()
            const slide = findChild(panel.contentItem, "keyboard-slide")
            const bridge = panel.nativeBridge
            const before = bridge.dismissals
            try {
                for (const unlockFirst of [false, true]) {
                    bridge.dockVisibilityChanged(false)
                    panel.sessionLocked = true
                    compare(slide.displacement, 1)
                    bridge.dockVisibilityChanged(true)
                    tryVerify(() => slide.displacement > 0 && slide.displacement < 1)
                    tryCompare(slide, "displacement", 0)
                    if (unlockFirst)
                        panel.sessionLocked = false
                    bridge.dockVisibilityChanged(false)
                    tryVerify(() => slide.displacement > 0 && slide.displacement < 1)
                    const progress = slide.displacement
                    panel.sessionLocked = false
                    verify(slide.displacement >= progress)
                    tryCompare(slide, "displacement", 1)
                    compare(bridge.dismissals, before)
                }
            } finally {
                panel.sessionLocked = false
                bridge.dockVisibilityChanged(false)
            }
        }

        function test_lockSlide() {
            openKeyboard()
            const grip = findChild(panel.contentItem, "keyboard-slide-grip")
            const slide = findChild(panel.contentItem, "keyboard-slide")
            const before = panel.nativeBridge.dismissals
            const previousPin = panel.lockPin
            const previousSlide = panel.slideToHide
            try {
                panel.slideToHide = false
                panel.nativeBridge.dockVisibilityChanged(true)
                panel.sessionLocked = true
                panel.lockPin = false
                const hide = findChild(panel.contentItem, "hide-keyboard")
                verify(!hide || (!hide.visible && !hide.enabled))
                verify(grip.visible)
                tryCompare(slide, "displacement", 0)
                panel.hideKeyboard()
                compare(panel.nativeBridge.dismissals, before)
                for (let i = 0; i < 2; ++i) {
                    panel.lockPin = i === 1
                    if (panel.lockPin) {
                        tryVerify(() => !!findChild(panel.contentItem, "lock-pin-0"))
                        verify(!findChild(panel.contentItem, "lock-pin-hide"))
                    }
                    const finger = touchEvent(grip)
                    const x = Math.round(grip.width / 2)
                    const y = Math.round(grip.height / 2)
                    finger.press(0, grip, x, y).commit()
                    verify(slide.dragging)
                    finger.move(0, panel.contentItem, x, y + panel.height * 0.6).commit()
                    finger.release(0, panel.contentItem, x, y + panel.height * 0.6).commit()
                    tryCompare(panel.nativeBridge, "dismissals", before + i + 1)
                    panel.nativeBridge.dockVisibilityChanged(false)
                    panel.nativeBridge.dockVisibilityChanged(true)
                    tryCompare(slide, "displacement", 0)
                    compare(panel.nativeBridge.slideOffset, 0)
                }
                panel.lockPin = false
                panel.sessionLocked = false
                verify(!grip.visible)
                tryVerify(() => !!findChild(panel.contentItem, "hide-keyboard")?.visible)
                compare(panel.slideToHide, false)
            } finally {
                panel.lockPin = previousPin
                panel.sessionLocked = false
                panel.nativeBridge.dockVisibilityChanged(false)
                panel.slideToHide = previousSlide
            }
        }

        function test_stockPreview() {
            panel.keyPreview = true
            openKeyboard()
            panel.clipboardAvailable = true
            for (const letter of ["a", "q", "z"]) {
                const q = keys.find(k => k.text === letter)
                const preview = panel.inputPanel.keyboard.characterPreview
                const input = touchEvent(q)
                input.press(0, q, q.width/2, q.height/2).commit()
                tryCompare(preview, "visible", true)
                verify(preview.scale < 1)
                tryCompare(preview, "scale", 1)
                const p = preview.mapToItem(panel.contentItem, 0, 0)
                verify(p.x >= 0 && p.y >= 0 && p.x + preview.width <= panel.width && p.y + preview.height <= panel.height)
                if (letter === "q")
                    verify(p.x >= q.width)
                input.release(0,q,q.width/2,q.height/2).commit()
                tryCompare(preview, "visible", false)
            }
            const bubble = panel.inputPanel.keyboard.characterPreview
            const a = keys.find(k => k.text === "a")
            const input = touchEvent(a)
            panel.keyPreview = false
            input.press(0, a, a.width/2, a.height/2).commit()
            wait(45)
            verify(!bubble.visible)
            panel.keyPreview = true
            tryCompare(bubble, "visible", true)
            panel.clipboardAvailable = false
            verify(!bubble.visible)
            input.release(0, a, a.width/2, a.height/2).commit()
            panel.showNumbers = true
            panel.clipboardAvailable = true
            wait(50)
            const number = findChild(panel.contentItem, "normal-number-5")
            const cap = findChild(panel.contentItem, "number-preview")
            mousePress(number, number.width/2, number.height/2)
            tryCompare(cap, "visible", true)
            compare(cap.item.text, "5")
            mouseRelease(number, number.width/2, number.height/2)
            tryCompare(cap, "visible", false)
            panel.showNumbers = false
            panel.clipboardAvailable = false
        }

        function test_choices_and_input() {
            openKeyboard()
            panel.showModifiers = true
            panel.showArrows = true
            panel.showNumbers = true
            panel.showHomeEnd = false
            tryVerify(() => findChild(panel.contentItem, "normal-control-key")?.visible === true)
            const left = findChild(panel.contentItem, "normal-navigation-" + Qt.Key_Left)
            verify(left.visible)
            verify(!findChild(panel.contentItem, "normal-navigation-" + Qt.Key_Home))
            panel.showHomeEnd = true
            wait(80)
            const home = findChild(panel.contentItem, "normal-navigation-" + Qt.Key_Home)
            verify(home && home.visible)
            mouseClick(home, home.width / 2, home.height / 2)
            compare(panel.nativeBridge.navigation[panel.nativeBridge.navigation.length - 1], [Qt.Key_Home, 1])
            mouseClick(findChild(panel.contentItem, "normal-number-5"))
            compare(panel.nativeBridge.typed[panel.nativeBridge.typed.length - 1], "5")
            const ctrl = findChild(panel.contentItem, "normal-control-key")
            mouseClick(ctrl)
            verify(ctrl.checked)
            const c = keys.find(key => key.text === "c")
            mouseClick(c)
            compare(panel.nativeBridge.shortcuts[panel.nativeBridge.shortcuts.length - 1], [Qt.Key_C, "c", true, false])
            verify(!ctrl.checked)
            panel.showNumbers = false
            verify(!findChild(panel.contentItem, "normal-number-row"))
            panel.showArrows = false
            verify(!left.visible)
            panel.showModifiers = false
        }
        function test_hints_and_opacity() {
            openKeyboard()
            panel.showAlternativeHints = true
            const q = keys.find(key => key.text === "q")
            tryCompare(q, "smallText", "@")
            verify(q.smallTextVisible)
            verify(q.effectiveAlternativeKeys.includes("@"))
            panel.showAlternativeHints = false
            tryCompare(q, "smallTextVisible", false)
            panel.showAlternativeHints = true
            const keyPanel = q.children.find(child => child.item && child.item.control === q).item
            verify(keyPanel.background.shadow.size > 0)
            panel.blurBackground = true
            tryVerify(() => Math.abs(keyPanel.background.color.a - 0.20) < 0.015)
            compare(keyPanel.background.shadow.size, 0)
            panel.keyOpacity = 50
            tryVerify(() => Math.abs(keyPanel.background.color.a - 0.50) < 0.015)
            panel.blurBackground = false
            tryCompare(keyPanel.background.shadow, "size", 3)
            panel.keyOpacity = 20
        }
        function test_blur_during_dock_slide() {
            openKeyboard()
            const slide = findChild(panel.contentItem, "keyboard-slide")
            const bridge = panel.nativeBridge
            const height = slide.height
            verify(height > 16)
            try {
                panel.blurBackground = true
                tryCompare(panel, "blurActive", true)
                for (const rows of [16, 9, 8, 7, 4, 2, 1, 3, 7, 8, 12]) {
                    slide.reset(1 - rows / height)
                    compare(bridge.slideHeight, rows)
                    if (rows < 8)
                        verify(!panel.blurActive)
                    else
                        tryCompare(panel, "blurActive", true)
                    verify(panel.blurBackground)
                    compare(slide.height, height)
                }
                // A queued activation must not re-enable a clipped or disabled effect.
                slide.reset(1)
                compare(bridge.slideHeight, 1)
                verify(!panel.blurActive)
                slide.reset()
                panel.blurBackground = false
                wait(0)
                verify(!panel.blurActive)
                compare(bridge.slideHeight, height)
                verify(panel.inputPanel.active)
            } finally {
                panel.blurBackground = false
                slide.reset()
            }
        }
        function test_static_action_uses_symbolic_icon() {
            openKeyboard()
            const bridge = panel.nativeBridge
            const count = bridge.entryRequests
            const hide = findChild(panel.contentItem, "hide-keyboard")
            const available = panel.staticAvailable
            const symbolic = bridge.symbolicPad
            try {
                bridge.staticAvailableChanged(true)
                bridge.symbolicPad = true
                mousePress(hide, hide.width / 2, hide.height / 2)
                tryVerify(() => !!panel.modeMenu?.opened)
                mouseRelease(hide, hide.width / 2, hide.height / 2)
                const action = findChild(panel.modeMenu.contentItem, "request-static-mode")
                verify(action.visible)
                compare(action.icon.name, "input-touchpad-symbolic")
                bridge.symbolicPad = false
                compare(action.icon.name, "input-touchpad")
                bridge.staticAvailableChanged(false)
                verify(!action.visible)
                compare(action.icon.name, "")
                bridge.symbolicPad = true
                bridge.staticAvailableChanged(true)
                tryCompare(action, "visible", true)
                compare(action.icon.name, "input-touchpad-symbolic")
                mouseClick(action)
                tryVerify(() => !panel.modeMenu)
                compare(bridge.entryRequests, count + 1)
            } finally {
                bridge.symbolicPad = symbolic
                bridge.staticAvailableChanged(available)
                panel.modeMenu?.close()
            }
        }

        function test_hide_and_popups() {
            openKeyboard()
            const hide = findChild(panel.contentItem, "hide-keyboard")
            verify(hide !== null)
            verify(!panel.modeMenu)
            compare(panel.languageSelector, null)
            const before = panel.nativeBridge.dismissals
            mousePress(hide, hide.width / 2, hide.height / 2)
            tryVerify(() => !!panel.modeMenu?.opened)
            const menu = panel.modeMenu
            tryVerify(() => panel.warmSurface?.status === Component.Ready)
            verify(!panel.floatingWindow)
            mouseRelease(hide, hide.width / 2, hide.height / 2)
            compare(panel.nativeBridge.dismissals, before)
            verify(findChild(menu.contentItem, "open-pc-keyboard").visible)
            verify(findChild(menu.contentItem, "open-floating-keyboard").visible)
            verify(findChild(menu.contentItem, "voice-keyboard").visible)
            verify(findChild(menu.contentItem, "toggle-keyboard-background-blur").visible)
            panel.nativeBridge.settingsRequests = []
            mouseClick(findChild(menu.contentItem, "open-keyboard-options"))
            compare(panel.nativeBridge.settingsRequests, ["typing"])
            tryVerify(() => !panel.modeMenu)
            compare(panel.warmSurface, null)
            const lang = keys.find(key => key.objectName === "changeLanguageKey")
            mouseClick(lang)
            tryCompare(panel.languageSelector, "opened", true)
            verify(panel.languageSelector.locales.includes("en_US"))
            panel.languageSelector.close()
            tryCompare(panel, "languageSelector", null)
            mouseClick(hide, hide.width / 2, hide.height / 2)
            tryCompare(panel.nativeBridge, "dismissals", before + 1)
        }
        function test_bayesian_context() {
            openKeyboard()
            const shared = findChild(panel.contentItem, "shared-keyboard")
            const bridge = panel.nativeBridge
            try {
                bridge.glideContextChanged(true)
                panel.showWordSuggestions = true
                bridge.dockVisibilityChanged(true)
                bridge.toolsContextChanged(false, "İ")
                bridge.suggestionsReady(panel.suggestionLocale, "İ", ["İzmir", "izle", "ilk", "ışık"])
                compare(shared.contactPredictions, "zzl")
                panel.touchUpdating = true
                compare(shared.contactPredictions, "")
                panel.touchUpdating = false
                bridge.privacyContextChanged(false, true)
                compare(shared.contactPredictions, "")
            } finally {
                bridge.privacyContextChanged(false, false)
                bridge.dockVisibilityChanged(false)
                bridge.glideContextChanged(false)
                panel.showWordSuggestions = false
            }
        }

        function test_glide_after_alternatives() {
            openKeyboard()
            panel.showWordSuggestions = false
            panel.glideAllowed = true
            const swipe = findChild(panel.contentItem, "keyboard-glide")
            const q = keys.find(k => k.text === "q")
            const w = keys.find(k => k.text === "w")
            const e = keys.find(k => k.text === "e")
            const input = touchEvent(q)
            try {
                for (const late of [false, true]) {
                    panel.nativeBridge.tracePoints = 0
                    panel.glideWords = late ? [] : ["eski"]
                    wait(40)
                    const height = panel.inputPanel.keyHeight
                    input.press(0, q, q.width/2, q.height/2).commit()
                    if (late)
                        panel.glideWords = ["geç"]
                    input.move(0, w, w.width/2, w.height/2).commit()
                    wait(32)
                    input.move(0, e, e.width/2, e.height/2).commit()
                    wait(32)
                    const tracking = swipe.tracking
                    const stable = panel.inputPanel.keyHeight === height
                    input.release(0, e, e.width/2, e.height/2).commit()
                    verify(stable && tracking)
                    verify(panel.nativeBridge.tracePoints >= 3)
                    compare(swipe.points.length, 0)
                    compare(panel.dockToolsHeight, 0)
                }
            } finally {
                panel.clearGlideChoices()
                panel.glideAllowed = false
            }
        }

        function test_glide_intent() {
            openKeyboard()
            panel.glideAllowed = true
            const q = keys.find(k => k.text === "q")
            const w = keys.find(k => k.text === "w")
            const e = keys.find(k => k.text === "e")
            const input = touchEvent(q)
            const swipe = findChild(panel.contentItem, "keyboard-glide")
            panel.nativeBridge.tracePoints = 0
            function stroke(from, middle, target, end) {
                input.press(0, q, q.width * from, q.height / 2).commit()
                input.move(0, q, q.width * middle, q.height / 2).commit()
                wait(32)
                input.move(0, target, target.width * end, target.height / 2).commit()
                wait(32)
                const active = swipe.tracking
                input.release(0, target, target.width * end, target.height / 2).commit()
                return active
            }
            try {
                // A little roll and a discontinuous jump must not take over Qt's press.
                verify(!stroke(0.5, 0.74, e, 0.5))
                verify(!stroke(0.04, 0.5, q, 0.97))
                compare(panel.nativeBridge.tracePoints, 0)
                // Keep short words made of two neighbouring keys possible.
                verify(stroke(0.5, 0.95, w, 0.5))
                verify(panel.nativeBridge.tracePoints >= 3)
            } finally {
                panel.glideAllowed = false
            }
        }

        function test_glide_interrupted_mid_word() {
            openKeyboard()
            panel.glideAllowed = true
            const q = keys.find(k => k.text === "q")
            const w = keys.find(k => k.text === "w")
            const e = keys.find(k => k.text === "e")
            const input = touchEvent(q)
            const swipe = findChild(panel.contentItem, "keyboard-glide")
            panel.nativeBridge.tracePoints = 0
            try {
                input.press(0, q, q.width/2, q.height/2).commit()
                input.move(0, w, w.width/2, w.height/2).commit()
                wait(32)
                input.move(0, e, e.width/2, e.height/2).commit()
                tryCompare(swipe, "tracking", true)
                input.stationary(0).press(1, q, q.width/2, q.height/2).commit()
                tryCompare(swipe, "tracking", false)
                input.release(0, e, e.width/2, e.height/2).stationary(1).commit()
                input.release(1, q, q.width/2, q.height/2).commit()
                compare(panel.nativeBridge.tracePoints, 0)
                compare(swipe.points.length, 0)
            } finally {
                panel.glideAllowed = false
            }
        }

        function test_glide_long_trace() {
            openKeyboard()
            const swipe = findChild(panel.contentItem, "keyboard-glide")
            try {
                for (let i = 0; i <= 360; ++i)
                    swipe.append(i * 3, i === 41 ? 30 : i === 173 ? -40 : 0)
                verify(swipe.points.length <= 96)
                compare(swipe.points[0], Qt.point(0, 0))
                compare(swipe.points[swipe.points.length - 1], Qt.point(1080, 0))
                verify(swipe.points.some(p => p.y === 30))
                verify(swipe.points.some(p => p.y === -40))
            } finally {
                swipe.points = []
            }
        }

        function test_glide_continuity() {
            openKeyboard()
            panel.glideAllowed = true
            const q = keys.find(k => k.text === "q")
            const w = keys.find(k => k.text === "w")
            const e = keys.find(k => k.text === "e")
            const p = keys.find(k => k.text === "p")
            const input = touchEvent(q)
            const swipe = findChild(panel.contentItem, "keyboard-glide")
            panel.nativeBridge.tracePoints = 0
            try {
                // A jump between far keys has no intermediate contact.
                input.press(0, q, q.width/2, q.height/2).commit()
                input.move(0, p, p.width/2, p.height/2).commit()
                wait(35)
                const jumped = swipe.tracking
                input.release(0, p, p.width/2, p.height/2).commit()
                verify(!jumped)
                // A second thumb must not rearm a swipe after the first lifts.
                input.press(0, p, p.width/2, p.height/2).commit()
                input.stationary(0).press(1, q, q.width/2, q.height/2).commit()
                const overlap = swipe.touchId
                input.release(0, p, p.width/2, p.height/2).stationary(1).commit()
                input.move(1, w, w.width/2, w.height/2).commit()
                wait(35)
                input.move(1, e, e.width/2, e.height/2).commit()
                wait(35)
                input.release(1, e, e.width/2, e.height/2).commit()
                compare(overlap, -1)
                compare(panel.nativeBridge.tracePoints, 0)
                input.press(0, q, q.width/2, q.height/2).commit()
                input.move(0, w, w.width/2, w.height/2).commit()
                wait(35)
                const drifted = swipe.tracking
                input.release(0, w, w.width/2, w.height/2).commit()
                verify(!drifted)
                compare(panel.nativeBridge.tracePoints, 0)
            } finally {
                panel.glideAllowed = false
            }
        }
        function test_glide_above_key_surface() {
            openKeyboard()
            panel.glideAllowed = true
            const q = keys.find(key => key.text === "q")
            const e = keys.find(key => key.text === "e")
            const input = touchEvent(q)
            input.press(0, q, q.width / 2, q.height / 2).commit()
            const w = keys.find(key => key.text === "w")
            input.move(0, w, w.width / 2, w.height / 2).commit()
            wait(35)
            input.move(0, e, e.width / 2, e.height / 2).commit()
            wait(35)
            const trail = findChild(panel.contentItem, "keyboard-glide-trail")
            tryCompare(trail, "active", true)
            verify(trail.z > panel.inputPanel.keyboard.keyboardInputArea.z)
            verify(trail.parent === panel.inputPanel.keyboard.keyboardInputArea.parent)
            const firstSegment = trail.item.children.find(child => child.span > 0)
            verify(!!firstSegment)
            const length = firstSegment.span
            const count = trail.item.children.length
            const r = keys.find(key => key.text === "r")
            input.move(0, r, r.width / 2, r.height / 2).commit()
            tryVerify(() => trail.item.children.length > count)
            compare(firstSegment.span, length)
            input.release(0, r, r.width / 2, r.height / 2).commit()
            tryCompare(trail, "item", null)
            verify(panel.nativeBridge.tracePoints >= 2)
            panel.glideAllowed = false
        }
        function test_touchSuggestions() {
            openKeyboard()
            const bridge = panel.nativeBridge
            const bar = findChild(panel.contentItem, "touch-suggestion-bar")
            const keyHeight = panel.inputPanel.keyHeight
            try {
                bridge.glideContextChanged(true)
                verify(!bridge.touchSuggestions && !bar.visible)
                panel.showWordSuggestions = true
                verify(!bridge.touchSuggestions)
                bridge.dockVisibilityChanged(true)
                tryCompare(bar, "visible", true)
                verify(bridge.touchSuggestions)
                compare(panel.inputPanel.keyHeight, keyHeight - bar.height)
                bridge.toolsContextChanged(false, "me")
                bridge.toolsContextChanged(false, "mer")
                tryCompare(panel, "touchWords", ["merbc"])
                bridge.suggestionsReady("xx", "mer", ["wrong"])
                bridge.suggestionsReady(panel.suggestionLocale, "me", ["late"])
                compare(bar.words, ["merbc"])
                const item = findChild(bar, "touch-suggestion-0")
                tryVerify(() => item.width > 0)
                mouseClick(item)
                compare(bridge.pressedWord, "mer")
                compare(bridge.chosenWord, "merbc")
                compare(bridge.requestedSlots, bar.capacity)
                compare(bar.slotsForWidth(360), 3)
                compare(bar.slotsForWidth(854), 6)
                compare(bar.slotsForWidth(1280), 9)
                compare(bar.slotsForWidth(5000), 12)
                const originalWidth = item.width
                bridge.toolsContextChanged(false, "m")
                compare(bar.words, ["merbc"])
                verify(bar.updating)
                mouseClick(item)
                compare(bridge.chosenWord, "merbc")
                compare(bridge.pressedWord, "mer")
                tryCompare(panel, "touchWords", ["mbc"])
                compare(item, findChild(bar, "touch-suggestion-0"))
                bridge.suggestionsReady(panel.suggestionLocale, "m", ["merhabalarmerhabalar", "mavi"])
                compare(item.width, originalWidth)
                compare(item.contentItem.renderType, Text.NativeRendering)
                compare(item.contentItem.textFormat, Text.PlainText)
                panel.glideWords = ["test"]
                verify(!bar.visible)
                panel.clearGlideChoices()
                verify(bar.visible)
                bridge.toolsContextChanged(false, "")
                tryCompare(panel, "touchWords", ["sonraki", "kelime"])
                const next = findChild(bar, "touch-suggestion-0")
                mouseClick(next)
                compare(bridge.pressedWord, "")
                compare(bridge.chosenWord, "sonraki")
                compare(panel.inputPanel.keyHeight, keyHeight - bar.height)
                bridge.terminalContextChanged(true)
                verify(!bar.visible && !bridge.touchSuggestions)
                bridge.terminalContextChanged(false)
                bridge.privacyContextChanged(false, true)
                verify(!bar.visible && !bridge.touchSuggestions)
                bridge.privacyContextChanged(false, false)
                bridge.glideContextChanged(false)
                verify(!bar.visible && !bridge.touchSuggestions)
                compare(panel.inputPanel.keyHeight, keyHeight)
            } finally {
                panel.showWordSuggestions = false
                bridge.dockVisibilityChanged(false)
                bridge.toolsContextChanged(false, "")
                bridge.terminalContextChanged(false)
                bridge.privacyContextChanged(false, false)
                bridge.glideContextChanged(false)
            }
        }

        function test_dictionary_language() {
            openKeyboard()
            const original = VirtualKeyboardSettings.locale
            const next = original === "tr_TR" ? "en_US" : "tr_TR"
            VirtualKeyboardSettings.locale = next
            tryCompare(panel.nativeBridge, "dictionaryLocale", next)
            VirtualKeyboardSettings.locale = original
            tryCompare(panel.nativeBridge, "dictionaryLocale", original)
        }
        function test_private_typing() {
            openKeyboard()
            const bridge = panel.nativeBridge
            const shield = findChild(panel.contentItem, "private-typing-indicator")
            const clipboard = findChild(panel.contentItem, "open-keyboard-clipboard")
            const hide = findChild(panel.contentItem, "hide-keyboard")
            bridge.clipboardContextChanged(true)
            tryCompare(clipboard, "visible", true)
            const slot = clipboard.width
            mousePress(hide)
            tryVerify(() => !!panel.modeMenu?.opened)
            mouseRelease(hide)
            const toggle = findChild(panel.modeMenu.contentItem, "private-typing-toggle")
            verify(toggle.enabled)
            mouseClick(toggle)
            tryCompare(shield, "visible", true)
            tryVerify(() => !panel.modeMenu?.visible)
            compare(shield.width, slot)
            verify(panel.privateManual && !clipboard.visible)
            verify(shield.pressed === undefined)
            verify(shield.clicked === undefined)
            verify(!shield.activeFocus)
            const shared = findChild(panel.contentItem, "shared-keyboard")
            compare(shared.joinKeyContacts, true)
            panel.showClipboard()
            verify(!panel.clipboardMenu?.visible)
            bridge.setPrivateTyping(false)
            tryCompare(clipboard, "visible", true)
            panel.showClipboard()
            tryVerify(() => !!panel.clipboardMenu?.opened)
            bridge.privacyContextChanged(true, false)
            tryVerify(() => !panel.clipboardMenu?.visible)
            verify(shield.visible && !clipboard.visible)
            compare(shared.joinKeyContacts, false)
            compare(shared.contactLayout, null)
            const letter = keys.find(k => k.text === "a")
            taps.clear()
            for (let i = 0; i < 2; ++i) {
                const input = touchEvent(letter)
                input.press(0, letter, letter.width / 2, letter.height / 2).commit()
                input.release(0, letter, letter.width / 2, letter.height / 2).commit()
            }
            tryCompare(taps, "count", 2)
            compare(taps.signalArguments.map(tap => tap[0]), [Qt.Key_A, Qt.Key_A])
            verify(!shield.activeFocus && shield.visible)
            mousePress(hide)
            tryVerify(() => !!panel.modeMenu?.opened)
            mouseRelease(hide)
            verify(!findChild(panel.modeMenu.contentItem, "private-typing-toggle").enabled)
            panel.modeMenu.close()
            tryVerify(() => !panel.modeMenu?.visible)
            bridge.privacyContextChanged(false, false)
            tryCompare(clipboard, "visible", true)
            verify(!shield.visible)
            bridge.clipboardContextChanged(false)
        }
        function test_clipboard_share() {
            openKeyboard()
            const bridge = panel.nativeBridge
            bridge.clipboardContextChanged(true)
            bridge.submitted = []
            panel.showClipboard()
            const drawer = panel.clipboardMenu
            tryCompare(drawer, "opened", true)
            const r = drawer.request
            bridge.clipboardLoaded(r, 3, true, true, 1, ["pin", "other", "selected"], false)
            const find = name => findChild(drawer.contentItem, name)
            drawer.searching = true
            drawer.query = "selected"
            tryCompare(bridge, "filterRequest", [r, 3, "selected"])
            bridge.clipboardFiltered(r, 3, "selected", ["2"], ["selected"])
            tryVerify(() => !!find("keyboard-clipboard-share-2")?.visible)
            waitForRendering(find("keyboard-clipboard-share-2"))
            mouseClick(find("keyboard-clipboard-share-2"))
            tryCompare(drawer, "sharing", true)
            const t = drawer.shareToken
            compare(bridge.offered, [r, 3, t, 2])
            const sheet = find("clipboard-share")
            bridge.shareTargets(r, 2, t, ["stale"], "stale")
            bridge.shareTargets(r, 3, t - 1, ["old"], "old")
            compare(sheet.phase, "loading")
            bridge.shareTargets(r, 3, t, ["Phone", "Tablet"], "<b>selected</b>")
            tryVerify(() => !!find("share-target-1")?.visible)
            compare(find("share-preview").text, "<b>selected</b>")
            compare(find("share-preview").textFormat, Text.PlainText)
            verify(!find("share-send").enabled)
            drawer.activateSelection()
            verify(drawer.opened)
            mouseClick(find("share-target-1"))
            compare(bridge.submitted.length, 0)
            mouseClick(find("share-send"))
            compare(bridge.submitted, [[r, 3, t, 1]])
            bridge.shareResult(r, 3, t, false)
            compare(sheet.phase, "failed")
            mouseClick(find("share-refresh"))
            compare(bridge.offered, [r, 3, t + 1, 2])
            bridge.shareTargets(r, 3, t + 1, [], "selected")
            compare(sheet.phase, "empty")
            mouseClick(find("share-back"))
            tryCompare(drawer, "sharing", false)
            compare(drawer.query, "selected")
            mouseClick(find("keyboard-clipboard-share-2"))
            tryCompare(drawer, "sharing", true)
            bridge.clipboardContextChanged(false)
            tryCompare(panel, "clipboardMenu", null)
            compare(bridge.submitted.length, 1)
        }
        function test_clipboard_expiry() {
            openKeyboard()
            const bridge = panel.nativeBridge
            bridge.clipboardContextChanged(true)
            panel.showClipboard()
            const drawer = panel.clipboardMenu
            tryCompare(drawer, "opened", true)
            bridge.clipboardLoaded(drawer.request, 0, true, true, 1, ["pin", "old"], false)
            const button = name => findChild(drawer.contentItem, name)
            compare(drawer.expiryMinutes, 0)
            waitForRendering(button("clipboard-expiry"))
            mouseClick(button("clipboard-expiry"))
            tryVerify(() => !!button("clipboard-expiry-5")?.visible)
            mouseClick(button("clipboard-expiry-5"))
            compare(bridge.expiryMinutes, 5)
            compare(drawer.expiryMinutes, 5)
            compare(drawer.previews.length, 2)
            drawer.close()
            tryCompare(panel, "clipboardMenu", null)
            panel.showClipboard()
            const again = panel.clipboardMenu
            tryCompare(again, "opened", true)
            compare(again.expiryMinutes, 5)
            bridge.clipboardLoaded(again.request, 1, true, false, 1, ["pin"], false)
            compare(again.previews.length, 1)
            waitForRendering(again.contentItem)
            mouseClick(findChild(again.contentItem, "clipboard-expiry"))
            tryVerify(() => !!findChild(again.contentItem, "clipboard-expiry-0")?.visible)
            mouseClick(findChild(again.contentItem, "clipboard-expiry-0"))
            compare(bridge.expiryMinutes, 0)
            bridge.clipboardContextChanged(false)
            tryCompare(panel, "clipboardMenu", null)
        }

        function test_clipboard_images() {
            openKeyboard()
            const bridge = panel.nativeBridge
            const before = bridge.typed.length
            const pastes = bridge.pasted.length
            bridge.clipboardContextChanged(true)
            panel.showClipboard()
            const drawer = panel.clipboardMenu
            tryCompare(drawer, "opened", true)
            const r = drawer.request
            const action = findChild(drawer.contentItem, "clipboard-images")
            verify(!action.visible)
            bridge.clipboardLoaded(r, 0, true, false, 0, [], true)
            tryVerify(() => action.visible && action.width > 10)
            compare(drawer.gallery, null)
            compare(bridge.imageRequests.length, 0)
            mouseClick(action)
            tryVerify(() => !!drawer.gallery)
            compare(bridge.imageRequests[0], [r, 0])
            const samples = ["images", "clipboard"].map(name => Qt.resolvedUrl("../../qml/icons/" + name + ".svg").toString())
            const sizes = ["24 × 24", "24 × 24"]
            bridge.clipboardImages(r + 1, 0, samples, sizes)
            bridge.clipboardImages(r, 1, samples, sizes)
            compare(drawer.gallery.files.length, 0)
            bridge.clipboardImages(r, 0, samples, sizes)
            const card = name => findChild(drawer.contentItem, name)
            tryVerify(() => card("clipboard-image-0")?.status === Image.Ready)
            // Image loading can finish before the gallery has laid out its cards.
            tryVerify(() => drawer.gallery.height > 1 && card("clipboard-image-0").width > 1)
            waitForRendering(drawer.gallery)
            mouseClick(card("clipboard-image-0"))
            tryCompare(drawer.gallery, "zoomed", 0)
            tryVerify(() => card("clipboard-enlarged")?.status === Image.Ready)
            drawer.moveSelection(1)
            compare(drawer.gallery.zoomed, 1)
            drawer.activateSelection()
            tryCompare(drawer.gallery, "zoomed", -1)
            mouseClick(action)
            tryCompare(drawer, "gallery", null)
            bridge.clipboardImages(r, 0, samples, sizes)
            compare(drawer.gallery, null)
            mouseClick(action)
            tryVerify(() => !!drawer.gallery)
            bridge.clipboardImages(r, 0, [], [])
            verify(!drawer.gallery.loading)
            bridge.clipboardContextChanged(false)
            tryCompare(panel, "clipboardMenu", null)
            compare(bridge.typed.length, before)
            compare(bridge.pasted.length, pastes)
        }
        function test_clipboard_search() {
            openKeyboard()
            const bridge = panel.nativeBridge
            const before = bridge.typed.length
            bridge.clipboardContextChanged(true)
            panel.showClipboard()
            const drawer = panel.clipboardMenu
            tryCompare(drawer, "opened", true)
            const r = drawer.request
            bridge.clipboardLoaded(r, 7, true, true, 1, ["pin", "#a5F", "rgb(0, 128, 255)", "uzun kayıt"], false)
            compare(drawer.colorInfo("#a5F"), {hex:"#AA55FF", rgb:"rgb(170, 85, 255)"})
            compare(drawer.colorInfo("rgb(0, 128, 255)").hex, "#0080FF")
            compare(drawer.colorInfo("rgb(256, 0, 0)"), null)
            compare(drawer.colorInfo("#ff00cc!"), null)
            const find = name => findChild(drawer.contentItem, name)
            mouseClick(find("clipboard-search"))
            tryVerify(() => !!find("clipboard-key-ı"))
            const dotless = find("clipboard-key-ı")
            tryVerify(() => dotless.width > 12 && dotless.height > 12)
            const rows = find("clipboard-keys").rows
            compare(rows[0].join(""), "qwertyuıopğü")
            compare(rows[1].join(""), "asdfghjklşi")
            compare(rows[2].join(""), "zxcvbnmöç")
            mouseClick(dotless)
            mouseClick(find("clipboard-key-ş"))
            tryCompare(bridge, "filterRequest", [r, 7, "ış"])
            bridge.clipboardFiltered(r, 7, "ı", ["0"], ["stale"])
            bridge.clipboardFiltered(r, 6, "ış", ["0"], ["stale"])
            compare(drawer.results.length, 0)
            bridge.clipboardFiltered(r, 7, "ış", ["3"], ["…ışık"])
            tryVerify(() => !!find("keyboard-clipboard-pin-3"))
            mouseClick(find("keyboard-clipboard-pin-3"))
            compare(bridge.pinnedRow, [r, 7, 3])
            bridge.clipboardLoaded(r, 8, true, true, 2, ["pin", "uzun kayıt", "#a5F", "rgb(0, 128, 255)"], false)
            bridge.clipboardLoaded(r, 7, true, true, 1, ["obsolete"], false)
            tryCompare(bridge, "filterRequest", [r, 8, "ış"])
            bridge.clipboardFiltered(r, 7, "ış", ["3"], ["obsolete"])
            compare(drawer.results.length, 0)
            mouseClick(find("clipboard-key-⌫"))
            compare(drawer.query, "ı")
            mouseClick(find("clipboard-reset"))
            compare(drawer.results.length, 4)
            mouseClick(find("clipboard-key-?123"))
            tryVerify(() => find("clipboard-key-#")?.width > 12 && find("clipboard-key-#")?.height > 12)
            const hash = find("clipboard-key-#")
            mouseClick(hash)
            tryCompare(bridge, "filterRequest", [r, 8, "#"])
            bridge.clipboardFiltered(r, 8, "#", ["2"], ["#a5F"])
            drawer.moveSelection(-1)
            drawer.activateSelection()
            tryCompare(panel, "clipboardMenu", null)
            compare(bridge.pasted, [r, 8, 2])
            compare(bridge.typed.length, before)
            panel.showClipboard()
            tryVerify(() => !!panel.clipboardMenu?.opened)
            compare(panel.clipboardMenu.query, "")
            bridge.clipboardFiltered(r, 7, "#", ["1"], ["old"])
            compare(panel.clipboardMenu.results.length, 0)
            bridge.clipboardContextChanged(false)
            tryCompare(panel, "clipboardMenu", null)
        }
        function test_popup_drawer() {
            openKeyboard()
            panel.clipboardAvailable = true
            wait(100)
            const button = findChild(panel.contentItem, "open-keyboard-clipboard")
            verify(button.visible)
            mouseClick(button)
            tryCompare(panel.clipboardMenu, "opened", true)
            const firstRequest = panel.clipboardMenu.request
            compare(panel.clipboardMenu.height, panel.height)
            mouseClick(findChild(panel.clipboardMenu.contentItem, "close-clipboard"))
            tryCompare(panel, "clipboardMenu", null)
            mouseClick(button)
            tryCompare(panel.clipboardMenu, "opened", true)
            const nextRequest = panel.clipboardMenu.request
            verify(firstRequest !== nextRequest)
            panel.nativeBridge.clipboardLoaded(firstRequest, 1, true, true, 0, ["stale"], false)
            compare(panel.clipboardMenu.previews.length, 0)
            panel.nativeBridge.clipboardLoaded(nextRequest, 1, true, true, 0, ["current"], false)
            compare(panel.clipboardMenu.previews[0], "current")
            mouseClick(panel.contentItem, 8, panel.height / 2)
            tryCompare(panel, "clipboardMenu", null)
            panel.clipboardAvailable = false
            panel.emojiKey = true
            const smile = findChild(panel.contentItem, "emoji-key")
            verify(smile.visible)
            mouseClick(smile)
            const picker = panel.emojiMenu
            tryCompare(picker, "opened", true)
            const view = picker.contentItem
            tryVerify(() => view.ready && view.canBrowse)
            const pane = view.item
            const grid = findChild(pane, "emoji-grid")
            // The animated real may compare approximately equal one frame early.
            tryVerify(() => view.progressShown === 1)
            view.progressShown = 0.25
            const placeholder = findChild(view, "emoji-placeholder")
            verify(placeholder.visible)
            const firstCell = placeholder.children[0]
            compare(firstCell.x + firstCell.width / 2, grid.x + grid.cellWidth / 2)
            compare(firstCell.y + firstCell.height / 2, grid.y + grid.cellHeight / 2)
            view.progressShown = 1
            const catalog = findChild(pane, "emoji-catalog")
            compare(catalog.item.entries, null)
            catalog.active = false
            verify(view.ready && !view.canBrowse)
            pane.chooseGroup(1)
            compare(pane.group, 0)
            compare(pane.count, 24)
            compare(pane.glyph(12), "❤️")
            catalog.active = true
            tryVerify(() => view.canBrowse)
            let total = 0
            for (let i = 1; i < pane.categoryCount; i++) {
                pane.chooseGroup(i)
                verify(!!catalog.item.entries)
                tryVerify(() => pane.count > 0 && !!grid.itemAtIndex(0))
                compare(grid.itemAtIndex(0).text, pane.glyph(0))
                total += pane.count
            }
            verify(total >= 1800)
            pane.chooseGroup(0)
            compare(catalog.item.entries, null)
            tryCompare(pane, "count", 24)
            tryVerify(() => grid.itemAtIndex(12)?.text === "❤️")
            const before = panel.nativeBridge.typed.length
            mouseClick(grid.itemAtIndex(12))
            tryCompare(panel.nativeBridge.typed, "length", before + 1)
            compare(panel.nativeBridge.typed[before], "❤️")
            tryVerify(() => !panel.emojiMenu)
            mouseClick(smile)
            tryVerify(() => !!panel.emojiMenu?.opened)
            panel.nativeBridge.dockVisibilityChanged(false)
            tryVerify(() => !panel.emojiMenu)
            panel.emojiKey = false
        }
        function test_locked_settings() {
            panel.sessionLocked = true
            try {
                panel.nativeBridge.settingsRequests = []
                panel.showSettings()
                compare(panel.nativeBridge.settingsRequests, [])
                panel.publishSettingsState()
                compare(panel.nativeBridge.capabilities, [false, false, 0, false, 0, 0, false])
            } finally {
                panel.sessionLocked = false
            }
        }
        function test_panel_light_never_writes_in_docked_mode() {
            const bridge = panel.nativeBridge
            bridge.panelBrightnessChanged(-70)
            panel.adjustLight(5)
            panel.adjustLight(0)
            compare(bridge.lights, [])
            compare(panel.panelLight, 0)
        }
        function test_static_consent() {
            const bridge = panel.nativeBridge
            panel.setStaticOutput("Virtual-1", false)
            verify(!panel.staticMode)
            bridge.staticOfferChanged(20)
            tryCompare(bridge, "answers", [[20,false]])
            bridge.allowScreen = true
            for (const id of [21,22]) {
                bridge.staticOfferChanged(id)
                tryVerify(() => !!bridge.question && bridge.question.visible)
                verify((bridge.question.flags & Qt.Dialog) !== 0)
                compare(bridge.question.flags & Qt.FramelessWindowHint, 0)
                const yes = id === 22
                const button = findChild(bridge.question.contentItem, yes ? "static-yes" : "static-no")
                verify(button && button.visible)
                mouseClick(button)
                tryCompare(panel, "offeredPanel", 0)
                compare(bridge.answers[bridge.answers.length - 1], [id,yes])
                verify(!panel.staticMode)
            }
            bridge.allowScreen = false
        }
        function test_contact_privacy() {
            openKeyboard()
            const shared = findChild(panel.contentItem, "shared-keyboard")
            const bridge = panel.nativeBridge
            bridge.dockVisibilityChanged(true)
            verify(shared.contactSafe && shared.contactSar && !!shared.contactLayout)
            bridge.privacyContextChanged(false, true)
            verify(!shared.contactSar && !shared.contactSafe && !shared.contactLayout)
            bridge.privacyContextChanged(false, false)
            panel.sarGrip = false
            verify(!shared.contactSar && !!shared.contactLayout)
            panel.sarGrip = true
            panel.touchCorrection = false
            verify(!shared.contactSar && !shared.contactLayout)
            panel.touchCorrection = true
            bridge.sessionLockChanged(true)
            verify(!shared.contactSar && !shared.contactLayout)
            bridge.sessionLockChanged(false)
            bridge.dockVisibilityChanged(false)
            verify(!shared.contactSar)
        }

        function test_deep_sleep() {
            openKeyboard()
            const bridge = panel.nativeBridge
            const layout = panel.inputPanel.keyboard.keyboardLayoutLoader
            const timer = findChild(panel.contentItem, "keyboard-deep-sleep")
            const locale = VirtualKeyboardSettings.locale
            const trims = bridge.idleTrims
            bridge.dockVisibilityChanged(true)
            bridge.dockVisibilityChanged(false)
            tryCompare(findChild(panel.contentItem, "keyboard-slide"), "moving", false)
            bridge.dockBuffersIdle()
            tryVerify(() => timer.running)
            timer.triggered()
            tryCompare(bridge, "idleTrims", trims + 1)
            compare(layout.item, null)
            verify(!timer.running)
            bridge.clipboardContextChanged(true)
            tryVerify(() => !!layout.item)
            verify(timer.running && !panel.surfaceInUse)
            timer.triggered()
            compare(layout.item, null)
            bridge.dockVisibilityChanged(true)
            tryVerify(() => !!layout.item)
            compare(VirtualKeyboardSettings.locale, locale)
            timer.triggered()
            verify(!panel.sleeping)
            keys = []
            findKeys(layout.item)
            const key = keys.find(key => key.text === "ğ")
            verify(!!key)
            tryCompare(findChild(panel.contentItem, "keyboard-slide"), "moving", false)
            taps.clear()
            mouseClick(key)
            compare(taps.count, 1)
            bridge.clipboardContextChanged(false)
            bridge.dockVisibilityChanged(false)
        }

        function test_floating_edge_return() {
            openKeyboard()
            panel.showNumbers = true
            panel.toggleFloating()
            const surface = panel.floatingWindow
            const origin = Qt.rect(surface.marginLeft, surface.marginTop, surface.width, surface.height)
            try {
                tryCompare(surface, "progress", 1)
                const handle = findChild(surface.contentItem, "move-floating-keyboard")
                const digit = findChild(surface.contentItem, "normal-number-5")
                verify(!!digit && digit.visible)
                const finger = touchEvent(handle)
                const edge = surface.inset
                finger.press(0, handle, 100, 20).commit()
                finger.move(0, handle, 80, 12).commit()
                tryCompare(surface, "moving", true)
                finger.move(0, handle, 40 - origin.x, 6 - origin.y).commit()
                tryCompare(surface, "marginLeft", edge)
                compare(surface.marginTop, edge)
                const before = panel.nativeBridge.typed.length
                finger.stationary(0).press(1, digit, 10, 10).commit()
                compare(surface.marginLeft, edge)
                compare(surface.marginTop, edge)
                finger.stationary(0).release(1, digit, 10, 10).commit()
                // Returning from outside the limits must immediately move both axes.
                finger.move(0, handle, 50 - origin.x, 14 - origin.y).commit()
                tryCompare(surface, "marginLeft", edge + 10)
                compare(surface.marginTop, edge + 8)
                compare(panel.nativeBridge.typed.length, before)
                mouseClick(digit)
                compare(panel.nativeBridge.typed.length, before)
                finger.release(0, handle, 50 - origin.x, 14 - origin.y).commit()
                tryCompare(surface, "moving", false)
                mouseClick(digit)
                tryCompare(panel.nativeBridge.typed, "length", before + 1)
            } finally {
                surface.savePosition(origin)
                panel.showNumbers = false
                panel.leaveFloating(true)
                tryVerify(() => !panel.floatingOpen)
            }
        }

        function test_floating_move() {
            openKeyboard()
            panel.toggleFloating()
            try {
                const surface = panel.floatingWindow
                tryCompare(surface, "progress", 1)
                const handle = findChild(surface.contentItem, "move-floating-keyboard")
                const origin = Qt.rect(surface.marginLeft, surface.marginTop, surface.width, surface.height)
                const finger = touchEvent(handle)
                panel.nativeBridge.moveCommits = 0
                finger.press(0, handle, 20, 20).commit()
                finger.move(0, handle, 30, 14).commit()
                tryCompare(surface, "moving", true)
                finger.move(0, handle, 60, 2).commit()
                tryCompare(surface, "marginLeft", origin.x + 40)
                compare(surface.marginTop, origin.y - 18)
                verify(panel.nativeBridge.moveCommits > 0)
                compare(surface.resting, origin)
                finger.release(0, handle, 60, 2).commit()
                tryCompare(surface, "moving", false)
                compare(surface.resting.x, origin.x + 40)
                compare(surface.resting.y, origin.y - 18)
            } finally {
                panel.leaveFloating(true)
                tryVerify(() => !panel.floatingOpen)
            }
        }

        function test_floating_settings_data() {
            return [{tag: "touch", desktop: false, section: "display"},
                    {tag: "pc", desktop: true, section: "desktop"}]
        }

        function test_floating_settings(data) {
            openKeyboard()
            if (data.desktop)
                panel.toggleDesktop()
            else
                panel.toggleFloating()
            try {
                const surface = panel.floatingWindow
                tryCompare(surface, "progress", 1)
                const gear = findChild(surface.contentItem, "floating-settings")
                const menu = findChild(surface.contentItem, "floating-options")
                verify(!!gear && gear.visible)
                verify(!!menu && menu.visible)
                compare(gear.icon.name, "configure")
                verify(menu.icon.name !== gear.icon.name)
                panel.nativeBridge.settingsRequests = []
                const touch = touchEvent(gear)
                touch.press(0, gear).commit()
                touch.release(0, gear).commit()
                tryCompare(panel.nativeBridge, "settingsRequests", [data.section])
                verify(!panel.modeMenu)
                mouseClick(menu)
                tryVerify(() => !!panel.modeMenu?.opened)
                compare(panel.nativeBridge.settingsRequests, [data.section])
                mouseClick(findChild(panel.modeMenu.contentItem, "open-keyboard-options"))
                tryVerify(() => !panel.modeMenu)
                compare(panel.nativeBridge.settingsRequests, [data.section, data.section])
            } finally {
                panel.leaveFloating(true)
                tryVerify(() => !panel.floatingOpen)
            }
        }

        function test_floating_resize() {
            openKeyboard()
            panel.toggleFloating()
            const surface = panel.floatingWindow
            tryCompare(surface, "progress", 1)
            const button = name => findChild(surface.contentItem, name)
            const snapshot = () => Qt.rect(surface.marginLeft, surface.marginTop, surface.width, surface.height)
            const original = snapshot()
            try {
                mouseClick(button("resize-floating-keyboard"))
                verify(surface.resizing)
                const corner = button("resize-edge-" + (Qt.TopEdge | Qt.LeftEdge))
                const grip = touchEvent(corner)
                grip.press(0, corner, 18, 18).commit()
                grip.move(0, corner, 8, 10).commit()
                wait(20)
                grip.move(0, corner, -22, -12).commit()
                tryCompare(surface, "width", original.width + 40)
                compare(surface.height, original.height + 30)
                compare(surface.marginLeft, original.x - 40)
                compare(surface.marginTop, original.y - 30)
                compare(surface.keyboardHost.width, surface.width - 2 * surface.gutter)
                compare(surface.keyboardHost.height, surface.height - surface.header - surface.gutter)
                compare(panel.inputPanel.width, surface.keyboardHost.width)
                compare(surface.resting, original)
                grip.release(0, corner, -22, -12).commit()
                compare(surface.width, original.width + 40)
                surface.resizeFrom(original, Qt.TopEdge | Qt.LeftEdge, 0, 0)
                tryCompare(surface.keyboardHost, "width", original.width - 2 * surface.gutter)
                waitForRendering(surface.keyboardHost)
                const right = button("resize-edge-" + Qt.RightEdge)
                verify(right.visible)
                const touch = touchEvent(right)
                touch.press(0, right, 12, 24).commit()
                touch.move(0, right, 20, 24).commit()
                wait(20)
                touch.move(0, right, 27, 24).commit()
                tryCompare(surface, "width", original.width + 15, 400)
                compare(surface.keyboardHost.width, surface.width - 2 * surface.gutter)
                touch.stationary(0).press(1, surface.contentItem, 100, 90).commit()
                compare(surface.width, original.width + 15)
                touch.stationary(0).release(1, surface.contentItem, 100, 90).commit()
                touch.release(0, right, 12, 24).commit()
                surface.resizeFrom(original, Qt.RightEdge, 0, 0)
                taps.clear()
                mouseClick(keys.find(key => key.text === "ğ"))
                compare(taps.count, 0)
                for (const edge of [Qt.LeftEdge, Qt.RightEdge, Qt.TopEdge, Qt.BottomEdge]) {
                    verify(button("resize-edge-" + edge).visible)
                    surface.resizeFrom(original, edge, 12, 12)
                    const rect = surface.bounds
                    if (edge === Qt.LeftEdge || edge === Qt.TopEdge) {
                        compare(rect.x + rect.width, original.x + original.width)
                        compare(rect.y + rect.height, original.y + original.height)
                    } else {
                        compare(rect.x, original.x)
                        compare(rect.y, original.y)
                    }
                    compare(surface.resting, original)
                }
                surface.resizeFrom(original, Qt.TopEdge | Qt.LeftEdge, -45, -35)
                compare(surface.width, original.width + 45)
                compare(surface.height, original.height + 35)
                mouseClick(button("cancel-floating-resize"))
                compare(surface.bounds, original)
                mouseClick(button("resize-floating-keyboard"))
                surface.resizeFrom(original, Qt.BottomEdge | Qt.RightEdge, 30, 20)
                const result = snapshot()
                mouseClick(button("accept-floating-resize"))
                verify(!surface.resizing)
                compare(surface.resting, result)
                compare(surface.keyboardHost.width, result.width - 2 * surface.gutter)
                surface.beginResize()
                surface.resizeFrom(result, Qt.TopEdge | Qt.LeftEdge, -9999, -9999)
                verify(surface.bounds.x >= surface.inset && surface.bounds.y >= surface.inset)
                surface.finishResize(false)
                compare(surface.bounds, result)
            } finally {
                panel.leaveFloating(true)
                tryVerify(() => !panel.floatingOpen)
            }
        }

        function test_window_exclusivity() {
            openKeyboard()
            panel.showNumbers = true
            panel.showArrows = true
            panel.tabletLayout = true
            wait(80)
            const original = panel.inputPanel
            for (let i=0;i<3;i++) {
                panel.toggleFloating()
                wait(200)
                verify(!panel.visible)
                verify(panel.floatingWindow.visible)
                verify(!panel.split)
                verify(original.parent.parent === panel.floatingWindow.keyboardHost)
                verify(!!findChild(panel.floatingWindow.contentItem, "normal-number-5"))
                panel.toggleFloating()
                wait(200)
                verify(panel.visible)
                verify(panel.split)
                verify(original.parent.parent === panel.contentItem)
            }
            panel.tabletLayout = false
        }
        function test_geometry() {
            openKeyboard()
            panel.showNumbers = true
            panel.clipboardAvailable = true
            panel.tabletLayout = true
            panel.showArrows = true
            wait(140)
            const key = t => keys.find(k => k.text === t)
            const x = k => k.mapToItem(panel.contentItem, 0, 0).x
            const clip = findChild(panel.contentItem, "open-keyboard-clipboard")
            const erase = keys.find(k => k.key === Qt.Key_Backspace)
            verify(clip.visible)
            fuzzyCompare(clip.width, key("s").width, 1)
            fuzzyCompare(x(clip) + clip.width, x(erase) + erase.width, 1)
            verify(Math.abs(x(key("a")) - x(key("q"))) <= 1)
            verify(Math.abs(x(key("i")) + key("i").width - x(clip)) <= 1)
            verify(x(key("u")) - x(key("y")) > panel.width * 0.30)
            verify(x(key("j")) - x(key("h")) > panel.width * 0.30)
            verify(x(key("n")) - x(key("b")) > panel.width * 0.30)
            for (const homeEnd of [false, true]) {
                panel.showHomeEnd = homeEnd
                wait(80)
                const digits = Array.from("1234567890*-", label =>
                    findChild(panel.contentItem, "normal-number-" + label))
                for (const [i, digit] of digits.entries()) {
                    verify(digit.width > panel.width / 25)
                    verify(Math.abs(digit.width - digits[0].width) < 2)
                    if (i > 0)
                        verify(x(digit) >= x(digits[i-1]) + digits[i-1].width)
                }
                const mid = homeEnd ? 7 : 6
                verify(x(digits[mid]) - x(digits[mid-1]) > panel.width * 0.30)
            }
            verify(panel.inputPanel.height + panel.numberRowHeight <= panel.height + 1)
            panel.tabletLayout = false
            panel.clipboardAvailable = false
            panel.showNumbers = false
            panel.showArrows = false
        }
        function test_shift_drag() {
            openKeyboard()
            const h = InputContext.priv.shiftHandler
            h.capsLockActive = false
            h.shiftActive = false
            h.clearToggleShiftTimer()
            const shift = keys.find(k => k.key === Qt.Key_Shift)
            const input = touchEvent(shift)
            const before = panel.nativeBridge.typed.length
            for (const letter of ["i", "ı", "ğ"]) {
                const target = keys.find(k => k.text === letter)
                verify(!!target, letter)
                input.press(0, shift, shift.width / 2, shift.height / 2).commit()
                input.move(0, target, target.width / 2, target.height / 2).commit()
                input.release(0, target, target.width / 2, target.height / 2).commit()
                tryCompare(h, "shiftActive", false)
                verify(!h.capsLockActive)
            }
            compare(panel.nativeBridge.typed.slice(before), ["İ", "I", "Ğ"])
        }
        function test_mouseLetterOnce() {
            openKeyboard()
            const a = keys.find(k => k.text === "a")
            verify(!!a)
            taps.clear()
            for (let n = 0; n < 2; ++n) {
                mousePress(a, a.width / 2, a.height / 2)
                compare(taps.count, n)
                mouseRelease(a, a.width / 2, a.height / 2)
                compare(taps.count, n + 1)
                compare(taps.signalArguments[n][0], Qt.Key_A)
            }
        }
        function test_shift() {
            openKeyboard()
            const h = InputContext.priv.shiftHandler
            h.capsLockActive = false
            h.shiftActive = false
            h.clearToggleShiftTimer()
            const shift = keys.find(k => k.key === Qt.Key_Shift)
            const a = keys.find(k => k.text === "a")
            verify(!!shift)
            mouseClick(shift)
            verify(h.shiftActive)
            verify(!h.capsLockActive)
            mouseClick(a)
            verify(!h.shiftActive)
            verify(!h.capsLockActive)
            mouseClick(shift)
            mouseClick(shift)
            verify(h.capsLockActive)
            mouseClick(a)
            verify(h.capsLockActive)
            mouseClick(shift)
            verify(!h.capsLockActive)
        }
        function test_expandingPreview() {
            openKeyboard()
            panel.clipboardAvailable = true
            panel.keyPreview = true
            const picker = findChild(panel.contentItem, "character-choices")
            const bubble = panel.inputPanel.keyboard.characterPreview
            for (const letter of ["q", "ü", "a", "."]) {
                const key = keys.find(k => k.text === letter)
                const input = touchEvent(key)
                input.press(0, key, key.width/2, key.height/2).commit()
                tryCompare(bubble, "visible", true)
                tryCompare(bubble, "scale", 1)
                const p = bubble.mapToItem(picker, 0, 0)
                tryCompare(picker, "visible", true, 1200)
                const cap = findChild(picker, "choice-cap")
                verify(!!cap && !!cap.item)
                verify(!bubble.visible)
                fuzzyCompare(picker.start.x, p.x, 1)
                fuzzyCompare(picker.start.y, p.y, 1)
                if (letter === "q")
                    verify(picker.targetX >= picker.pressedKey.x + picker.pressedKey.width)
                if (letter === "ü")
                    verify(picker.targetX + picker.targetWidth <= picker.pressedKey.x)
                verify(picker.progress < 1)
                tryCompare(picker, "progress", 1)
                verify(cap.width > picker.start.width)
                verify(cap.x >= 0 && cap.y >= 0 && cap.x + cap.width <= picker.width + 1
                    && cap.y + cap.height <= picker.height + 1)
                const grid = findChild(picker, "choice-grid")
                input.move(0, grid, picker.cell * 1.5, picker.cell * 0.5).commit()
                tryCompare(picker, "selection", 1)
                const selected = picker.selected
                input.release(0, grid, picker.cell * 1.5, picker.cell * 0.5).commit()
                compare(panel.nativeBridge.typed.slice(-1)[0], selected)
                verify(!picker.visible && !cap.active)
            }
            panel.clipboardAvailable = false
        }

        function test_terminalKeys() {
            openKeyboard()
            panel.showTab = false
            panel.showModifiers = false
            const find = name => findChild(panel.contentItem, name)
            const tab = find("normal-navigation-" + Qt.Key_Tab)
            const ctrl = find("normal-control-key")
            const alt = find("normal-alt-key")
            verify(!tab.visible && !ctrl.visible && !alt.visible)
            panel.nativeBridge.terminalContextChanged(true)
            tryVerify(() => tab.visible && ctrl.visible && !alt.visible)
            const letter = keys.find(k => k.text === "s")
            tryVerify(() => Math.abs(tab.width - letter.width) <= 1)
            verify(!panel.showModifiers && !panel.showTab)
            panel.nativeBridge.privacyContextChanged(true, false)
            tryVerify(() => !tab.visible && !ctrl.visible)
            panel.nativeBridge.privacyContextChanged(false, false)
            tryVerify(() => tab.visible && ctrl.visible)
            const symbol = findChild(tab, "keyboard-symbol")
            verify(symbol !== null)
            compare(symbol.name, "keyboard-tab")
            tryCompare(symbol, "status", Image.Ready)
            const hide = find("keyboard-hide-icon")
            compare(hide.name, "input-keyboard-virtual-hide")
            tryCompare(hide, "status", Image.Ready)
            panel.nativeBridge.themeAvailable = false
            tryCompare(symbol, "name", "")
            tryCompare(hide, "name", "")
            tryCompare(symbol, "status", Image.Ready)
            tryCompare(hide, "status", Image.Ready)
            panel.nativeBridge.themeAvailable = true
            tryCompare(hide, "name", "input-keyboard-virtual-hide")
            mouseClick(ctrl)
            verify(ctrl.checked)
            panel.nativeBridge.terminalContextChanged(false)
            tryVerify(() => !tab.visible && !ctrl.visible && !ctrl.checked)
            panel.showModifiers = true
            panel.nativeBridge.terminalContextChanged(true)
            tryVerify(() => tab.visible && ctrl.visible && alt.visible)
            panel.nativeBridge.terminalContextChanged(false)
            tryVerify(() => !tab.visible && ctrl.visible && alt.visible)
            panel.showModifiers = false
        }

        function test_turkishFRow() {
            openKeyboard()
            const original = VirtualKeyboardSettings.locale
            const locales = Array.from(VirtualKeyboardSettings.activeLocales)
            try {
                VirtualKeyboardSettings.activeLocales = [...locales, "tr_TR@f"]
                VirtualKeyboardSettings.locale = "tr_TR@f"
                panel.showTab = true
                panel.clipboardAvailable = true
                const row = () => panel.inputPanel.keyboard.keyboardLayoutLoader.item?.children[1]
                tryVerify(() => row()?.children[0]?.text === "u")
                const tab = findChild(panel.contentItem, "normal-navigation-" + Qt.Key_Tab)
                const clip = findChild(panel.contentItem, "open-keyboard-clipboard")
                for (const split of [false, true]) {
                    panel.tabletLayout = split
                    waitForRendering(panel.contentItem)
                    const letter = row().children[0]
                    verify(tab.visible && clip.visible && letter.width > 0)
                    fuzzyCompare(tab.width, letter.width, 1)
                    fuzzyCompare(clip.width, letter.width, 1)
                }
            } finally {
                panel.showTab = false
                panel.clipboardAvailable = false
                panel.tabletLayout = false
                VirtualKeyboardSettings.locale = original
                VirtualKeyboardSettings.activeLocales = locales
            }
        }

        function test_integratedRows() {
            openKeyboard()
            panel.showTab = true
            panel.showNumbers = true
            panel.showModifiers = true
            panel.showArrows = true
            panel.clipboardAvailable = true
            panel.showHomeEnd = false
            wait(100)
            const find = name => findChild(panel.contentItem, name)
            const pos = key => key.mapToItem(panel.contentItem, 0, 0)
            const tab = find("normal-navigation-" + Qt.Key_Tab)
            const ctrl = find("normal-control-key")
            const alt = find("normal-alt-key")
            const shift = keys.find(k => k.key === Qt.Key_Shift)
            const language = keys.find(k => k.keyType === QtVirtualKeyboard.KeyType.ChangeLanguageKey)
            const q = keys.find(k => k.text === "q")
            const a = keys.find(k => k.text === "a")
            const first = find("normal-number-1")
            verify(tab.visible && ctrl.visible && alt.visible)
            fuzzyCompare(pos(tab).x, pos(shift).x, 1)
            const clipboard = find("open-keyboard-clipboard")
            const letter = keys.find(k => k.text === "s")
            fuzzyCompare(tab.width, letter.width, 1)
            fuzzyCompare(clipboard.width, letter.width, 1)
            const end = keys.find(k => k.key === Qt.Key_Backspace)
            fuzzyCompare(pos(clipboard).x + clipboard.width, pos(end).x + end.width, 1)
            fuzzyCompare(pos(tab).y + tab.height, pos(shift).y, 1)
            fuzzyCompare(pos(tab).x + tab.width, pos(a).x, 1)
            fuzzyCompare(pos(ctrl).x + ctrl.width, pos(alt).x, 1)
            fuzzyCompare(pos(alt).x + alt.width, pos(language).x, 1)
            fuzzyCompare(pos(first).x, pos(q).x, 1)
            fuzzyCompare(first.width, q.width, 1)
            fuzzyCompare(first.height, q.height, 2)
            compare(first.panelDelegate, panel.inputPanel.keyboard.style.keyPanel)
            verify(first.face && first.face.control.displayText === "1")
            panel.showTab = false
            panel.showNumbers = false
            panel.showModifiers = false
            panel.showArrows = false
            panel.clipboardAvailable = false
        }

        function test_lockPin() {
            openKeyboard()
            panel.lockPin = false
            panel.sessionLocked = true
            panel.showNumbers = true
            wait(100)
            const find = suffix => findChild(panel.contentItem, "lock-" + suffix)
            const toggle = find("show-pin")
            const height = panel.height
            verify(toggle.visible && toggle.width > 0)
            mouseClick(toggle)
            tryVerify(() => panel.pinVisible && !!find("pin-pad"))
            verify(!panel.inputPanel.visible && !toggle.visible)
            compare(panel.height, height)
            verify(!findChild(panel.contentItem, "normal-number-row"))
            mouseClick(find("pin-3"))
            mouseClick(find("pin-0"))
            compare(panel.nativeBridge.typed.slice(-2), ["3", "0"])
            mouseClick(find("pin-erase"))
            mouseClick(find("pin-enter"))
            compare(panel.nativeBridge.navigation.slice(-2), [[Qt.Key_Backspace, 1], [Qt.Key_Return, 1]])
            panel.sessionLocked = false
            tryVerify(() => !panel.pinVisible && panel.inputPanel.visible)
            verify(!toggle.visible)
            panel.sessionLocked = true
            tryVerify(() => !!find("pin-ABC"))
            mouseClick(find("pin-ABC"))
            tryVerify(() => !panel.pinVisible && toggle.visible)
            compare(panel.height, height)
            verify(!panel.lockPin)
            panel.sessionLocked = false
            panel.showNumbers = false
        }

        function test_numberExpansion() {
            openKeyboard()
            panel.showNumbers = true
            panel.clipboardAvailable = true
            panel.keyPreview = true
            const picker = findChild(panel.contentItem, "character-choices")
            const bubble = findChild(panel.contentItem, "number-preview")
            tryVerify(() => !!findChild(panel.contentItem, "normal-number-5"))
            const key = findChild(panel.contentItem, "normal-number-5")
            mousePress(key, key.width/2, key.height/2)
            tryCompare(bubble, "visible", true)
            tryCompare(bubble, "scale", 1)
            const p = bubble.mapToItem(picker, 0, 0)
            tryCompare(picker, "visible", true, 1200)
            fuzzyCompare(picker.start.x, p.x, 1)
            fuzzyCompare(picker.start.y, p.y, 1)
            compare(picker.selected, "%")
            const grid = findChild(picker, "choice-grid")
            mouseMove(grid, picker.cell * 2.5, picker.cell * 0.5)
            tryCompare(picker, "selection", 2)
            const expected = picker.selected
            mouseRelease(grid, picker.cell * 2.5, picker.cell * 0.5)
            compare(panel.nativeBridge.typed.slice(-1)[0], expected)
            verify(!picker.visible && !bubble.visible)
            panel.showNumbers = false
            panel.clipboardAvailable = false
        }

        function test_stationaryHint() {
            openKeyboard()
            panel.clipboardAvailable = true
            panel.keyPreview = true
            const picker = findChild(panel.contentItem, "character-choices")
            waitForRendering(panel.inputPanel)
            tryVerify(() => !!findChild(panel.contentItem, "open-keyboard-clipboard"))
            for (const [letter, symbol] of [["d", "₺"], ["f", "_"], ["h", "-"],
                    ["j", "+"], ["k", "("], ["l", ")"]]) {
                const key = keys.find(k => k.text === letter)
                const input = touchEvent(key)
                const x = Math.round(key.width / 2), y = Math.round(key.height / 2)
                input.press(0, key, x, y).commit()
                tryCompare(picker, "visible", true, 1200)
                compare(picker.selected, symbol)
                input.move(0, key, x + 1, y + 1).commit()
                tryCompare(picker, "progress", 1)
                input.move(0, key, x, y).commit()
                input.release(0, key, x, y).commit()
                compare(panel.nativeBridge.typed.slice(-1)[0], symbol, letter)
            }
            panel.clipboardAvailable = false
        }

        function test_hold() {
            openKeyboard()
            const q = keys.find(k => k.text === "q")
            const dot = keys.find(k => k.text === ".")
            const picker = findChild(panel.contentItem, "character-choices")
            const input = touchEvent(q)
            input.press(0, q, q.width / 2, q.height / 2).commit()
            tryCompare(picker, "visible", true, 1200)
            compare(picker.selected, "@")
            input.release(0, q, q.width / 2, q.height / 2).commit()
            tryCompare(picker, "visible", false)
            compare(panel.nativeBridge.typed.slice(-1)[0], "@")
            input.press(0, dot, dot.width / 2, dot.height / 2).commit()
            tryCompare(picker, "visible", true, 1200)
            const grid = findChild(panel.contentItem, "choice-grid")
            input.move(0, grid, picker.cell * 1.5, picker.cell * 1.5).commit()
            tryCompare(picker, "selection", picker.columns + 1)
            const expected = picker.selected
            input.release(0, grid, picker.cell * 1.5, picker.cell * 1.5).commit()
            compare(panel.nativeBridge.typed.slice(-1)[0], expected)
        }
        function test_erase_drag() {
            openKeyboard()
            const key = keys.find(k => k.key === Qt.Key_Backspace)
            const swipe = findChild(panel.contentItem, "keyboard-glide")
            const preview = findChild(panel.contentItem, "erase-preview")
            const x = Math.round(key.width / 2)
            const y = Math.round(key.height / 2)
            const input = touchEvent(key)
            const before = panel.nativeBridge.erasures.length
            for (const cancel of [true, false]) {
                input.press(0, key, x, y).commit()
                tryCompare(swipe, "erasing", true)
                input.move(0, key, x - 165, y).commit()
                tryCompare(preview, "active", true)
                verify(swipe.steps >= 3)
                compare(swipe.selectedText, "güzel bir gün")
                input.move(0, key, x - 31, y).commit()
                tryCompare(swipe, "selectedText", "gün")
                compare(panel.nativeBridge.erasures.length, before)
                if (cancel) {
                    input.move(0, key, x, y).commit()
                    tryCompare(preview, "active", false)
                }
                input.release(0, key, cancel ? x : x - 31, y).commit()
                tryCompare(swipe, "erasing", false)
                compare(swipe.selectedText, "")
                compare(panel.nativeBridge.erasures.length, before + (cancel ? 0 : 1))
            }
            compare(panel.nativeBridge.erasures.slice(-1)[0], [1, "gün"])
            // A rejected refresh and an interrupted verification must never
            // deliver a delayed erase to the editor.
            for (const accepted of [false, true]) {
                panel.nativeBridge.allowRefresh = accepted
                input.press(0, key, x, y).commit()
                input.move(0, key, x - 62, y).commit()
                tryCompare(swipe, "selecting", true)
                input.release(0, key, x - 62, y).commit()
                compare(swipe.erasing, accepted)
                swipe.cancel()
                wait(100)
                compare(panel.nativeBridge.erasures.length, before + 1)
            }
            panel.nativeBridge.eraseAllowed = false
            input.press(0, key, x, y).commit()
            compare(swipe.erasing, false)
            input.release(0, key, x, y).commit()
            panel.nativeBridge.eraseAllowed = true
        }
        function test_erase_options() {
            openKeyboard()
            const key = keys.find(k => k.key === Qt.Key_Backspace)
            const swipe = findChild(panel.contentItem, "keyboard-glide")
            const input = touchEvent(key)
            const x = Math.round(key.width / 2)
            const y = Math.round(key.height / 2)
            const before = panel.nativeBridge.erasures.length
            panel.swipeToErase = false
            input.press(0, key, x, y).commit()
            input.move(0, key, x - 80, y).commit()
            const off = swipe.erasing
            input.release(0, key, x - 80, y).commit()
            panel.swipeToErase = true
            verify(!off)
            input.press(0, key, x, y).commit()
            input.move(0, key, x - 95, y).commit()
            tryCompare(swipe, "selecting", true)
            const e = keys.find(k => k.text === "e")
            input.stationary(0).press(1, e, e.width/2, e.height/2).commit()
            input.release(0, key, x - 95, y).stationary(1).commit()
            input.release(1, e, e.width/2, e.height/2).commit()
            wait(100)
            compare(panel.nativeBridge.erasures.length, before)
        }
        function test_vertical_cursor() {
            openKeyboard()
            const key = keys.find(k => k.key === Qt.Key_Space)
            const input = touchEvent(key)
            const x = Math.round(key.width / 2)
            const y = Math.round(key.height / 2)
            const bridge = panel.nativeBridge
            const before = bridge.navigation.length
            verify(!panel.verticalSpaceCursor)
            for (const active of [false, true]) {
                panel.verticalSpaceCursor = active
                input.press(0, key, x, y).commit()
                wait(340)
                input.move(0, key, x + 2, y - 50).commit()
                wait(45)
                input.move(0, key, x + 3, y).commit()
                wait(45)
                input.release(0, key, x + 3, y).commit()
                compare(bridge.navigation.slice(before).map(row => row[0]), active ? [Qt.Key_Up, Qt.Key_Down] : [])
            }
            panel.verticalSpaceCursor = false
        }
        function test_space_cursor() {
            openKeyboard()
            const key = keys.find(key => key.key === Qt.Key_Space)
            verify(!!key)
            const input = touchEvent(key)
            const x = Math.round(key.width / 2)
            const y = Math.round(key.height / 2)
            const before = panel.nativeBridge.navigation.length
            input.press(0, key, x, y).commit()
            wait(360)
            input.move(0, key, x + 40, y).commit()
            wait(70)
            input.move(0, key, x - 36, y).commit()
            input.release(0, key, x - 36, y).commit()
            tryVerify(() => panel.nativeBridge.navigation.length > before + 1)
            compare(panel.nativeBridge.navigation[before][0], Qt.Key_Right)
            compare(panel.nativeBridge.navigation[before + 1][0], Qt.Key_Left)
        }
    }
}
