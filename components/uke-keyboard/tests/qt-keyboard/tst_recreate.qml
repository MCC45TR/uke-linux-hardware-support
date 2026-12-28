import QtQuick
import QtTest
import "../../qml" as Keyboard

Item {
    Keyboard.KeyboardPanel {
        id: panel
        flags: Qt.Window
        keyboardKnown: true
        sessionLocked: false
        requestedLocale: "tr_TR"
    }
    TestCase {
        name: "DockRecovery"
        when: windowShown

        function initTestCase() {
            Qt.application.organization = "UkeKeyboardTests"
        }

        function unplug(failures) {
            panel.visible = false
            panel.staticOutputName = "lease:DSI-1"
            panel.nativeBridge.failuresRemaining = failures
            panel.nativeBridge.restores = 0
            panel.nativeBridge.reopens = 0
            panel.setStaticOutput("", false)
        }
        function cleanup() {
            panel.nativeBridge.failuresRemaining = 0
            panel.dockOutputName = ""
            panel.setStaticOutput("", false)
            if (!panel.visible)
                panel.restorePanel()
        }

        function test_slide_follows_output() {
            const bridge = panel.nativeBridge
            const output = bridge.testOutput
            const slide = findChild(panel.contentItem, "keyboard-slide")
            try {
                for (const hz of [90, 120, 59.94, 144]) {
                    output.refreshRate = hz
                    compare(slide.refreshRate, hz)
                }
                bridge.testOutput = null
                compare(slide.refreshRate, 60)
                bridge.testOutput = output
                compare(slide.refreshRate, 144)
            } finally {
                output.refreshRate = 60
                bridge.testOutput = output
            }
        }

        function test_idle_dock_buffers() {
            const bridge = panel.nativeBridge
            const keyboard = panel.inputPanel
            const full = panel.dockKeysHeight
            panel.visible = true
            const slide = findChild(panel.contentItem, "keyboard-slide")
            tryCompare(slide, "moving", false)
            const restores = bridge.restores
            verify(full > 1)
            bridge.dockBuffersIdle()
            tryCompare(panel, "height", 1)
            bridge.dockBuffersIdle()
            compare(bridge.restores, restores + 1)
            for (let i = 0; i < 2; ++i) {
                bridge.dockVisibilityChanged(true)
                compare(panel.height, full)
                bridge.dockBuffersIdle()
                compare(panel.height, full)
                compare(panel.inputPanel, keyboard)
                bridge.dockVisibilityChanged(false)
                compare(panel.height, full)
                tryCompare(slide, "moving", false)
                bridge.dockBuffersIdle()
                tryCompare(panel, "height", 1)
                compare(bridge.restores, restores + i + 2)
                compare(panel.dockKeysHeight, full)
            }
            bridge.dockVisibilityChanged(true)
            bridge.dockVisibilityChanged(false)
            tryCompare(panel, "height", full)
        }

        function test_staticPeripherals() {
            const bridge = panel.nativeBridge
            const initial = bridge.entryRequests
            bridge.staticAvailableChanged(false)
            panel.requestStatic()
            compare(bridge.entryRequests, initial)
            bridge.staticAvailableChanged(true)
            panel.requestStatic()
            compare(bridge.entryRequests, initial + 1)
            panel.padWithKeyboard = true
            verify(bridge.padRequested)
            panel.shrinkWithMouse = true
            panel.staticPercent = 55
            bridge.physicalMouseChanged(true)
            verify(!panel.typingKeyboard)
            panel.setStaticOutput("lease:DSI-1", false)
            const surface = panel.hostWindow
            surface.leaseSize = Qt.size(1280, 854)
            surface.visible = true
            const deck = panel.actionDeck
            const pad = findChild(deck, "pc-touchpad-area")
            const area = findChild(pad, "pad-surface")
            const keys = findChild(deck, "pc-keys")
            tryVerify(() => deck.height > 300 && keys.visible)
            compare(deck.fraction, 0.7)
            compare(panel.staticPercent, 55)
            panel.shrinkWithMouse = false
            compare(deck.fraction, 0.55)
            panel.shrinkWithMouse = true
            const oldWidth = pad.settings.touchpadWidth
            bridge.typingKeyboardChanged(true)
            compare(panel.hostWindow, surface)
            verify(!keys.visible && !pad.sideKeys && !findChild(surface.leaseRoot, "static-layout").visible)
            tryCompare(pad, "height", deck.height)
            tryCompare(area, "width", deck.width)
            compare(pad.settings.touchpadWidth, oldWidth)
            panel.requestStatic()
            compare(bridge.entryRequests, initial + 1)
            bridge.physicalMouseChanged(false)
            compare(deck.fraction, 0)
            bridge.typingKeyboardChanged(false)
            tryVerify(() => keys.visible && deck.fraction === 0.55 && pad.height < deck.height)
            compare(panel.hostWindow, surface)
            surface.visible = false
            panel.setStaticOutput("", false)
            panel.padWithKeyboard = false
            bridge.staticAvailableChanged(false)
            tryCompare(panel, "visible", true)
        }

        function test_staticSurface() {
            panel.visible = true
            panel.requestActivate()
            panel.staticTouch = true
            panel.showNumbers = true
            Qt.inputMethod.show()
            tryVerify(() => !!findChild(panel.contentItem, "hide-keyboard"))
            const oldColor = panel.inputPanel.dockStyle.theme.keyTextColor.toString()
            panel.setStaticOutput("lease:DSI-1", false)
            const surface = panel.hostWindow
            verify(surface !== panel)
            // The offscreen QPA plugin has no DSI connector. Exercise the scene
            // without a lease or a physical output.
            surface.leaseSize = Qt.size(1280, 854)
            surface.visible = true
            const root = surface.leaseRoot
            const exits = panel.nativeBridge.normalRequests
            panel.hideKeyboard()
            compare(panel.nativeBridge.normalRequests, exits)
            const hide = findChild(root, "hide-keyboard")
            verify(hide && !hide.visible && !hide.enabled)
            const words = panel.inputPanel.wordList
            verify(!!words && !words.count)
            tryVerify(() => words.children.some(c => c.item && typeof c.item.color === "undefined"))
            panel.staticTheme = 2
            tryVerify(() => root.palette.window.hslLightness < 0.3 && root.palette.text.hslLightness > 0.8)
            panel.staticTheme = 1
            tryVerify(() => root.palette.window.hslLightness > 0.7 && root.palette.text.hslLightness < 0.3)
            panel.staticTheme = 0
            tryCompare(root.palette, "window", surface.palette.window)
            compare(panel.inputPanel.dockStyle.theme.keyTextColor.toString(), oldColor)
            const shade = findChild(root, "panel-shade")
            const clock = findChild(root, "panel-idle")
            compare(clock.interval, 120000)
            clock.triggered()
            tryCompare(shade, "visible", true)
            panel.nativeBridge.panelActivity()
            compare(shade.opacity, 0)
            verify(clock.running)
            panel.nativeBridge.panelSleepingChanged(true)
            compare(shade.opacity, 1)
            panel.nativeBridge.panelActivity()
            compare(shade.opacity, 1)
            panel.nativeBridge.panelSleepingChanged(false)
            compare(shade.opacity, 0)
            verify(clock.running)
            clock.triggered()
            tryCompare(shade, "visible", true)
            panel.staticProtection = false
            tryCompare(shade, "visible", false)
            panel.staticProtection = true
            panel.nativeBridge.settingsRequests = []
            findChild(root, "static-settings").clicked()
            compare(panel.nativeBridge.settingsRequests, ["static"])
            panel.nativeBridge.panelRefreshChanged(15, 90)
            compare(panel.motionRate, 90)
            panel.nativeBridge.panelRefreshChanged(5, 60)
            compare(panel.motionRate, 60)
            panel.nativeBridge.panelBrightnessChanged(-65)
            tryCompare(panel.nativeBridge, "capabilities", [false, true, 65, false, 5, 60, false])
            surface.visible = false
            panel.setStaticOutput("",false)
            tryCompare(panel, "visible", true)
            tryVerify(() => findChild(panel.contentItem, "hide-keyboard")?.visible)
        }

        function test_transientOutputLoss() {
            unplug(2)
            tryCompare(panel, "visible", true, 2200)
            compare(panel.nativeBridge.restores, 3)
            compare(panel.nativeBridge.reopens, 0)
            compare(panel.height, panel.desiredHeight)
        }

        function test_lateOutputWithoutPolling() {
            unplug(100)
            tryCompare(panel.nativeBridge, "restores", 6, 3200)
            wait(900)
            compare(panel.nativeBridge.restores, 6)
            verify(!panel.visible)
            panel.nativeBridge.failuresRemaining = 0
            panel.nativeBridge.dockOutputChanged("DSI-1")
            tryCompare(panel, "visible", true, 400)
            compare(panel.nativeBridge.restores, 7)
            compare(panel.nativeBridge.reopens, 0)
        }

        function test_reenterStaticCancelsRestore() {
            unplug(1)
            panel.setStaticOutput("lease:DSI-1", true)
            panel.nativeBridge.dockOutputChanged("DP-1")
            wait(240)
            verify(!panel.visible)
            compare(panel.nativeBridge.restores, 1)
            compare(panel.nativeBridge.reopens, 0)
        }
    }
}
