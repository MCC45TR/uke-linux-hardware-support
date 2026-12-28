pragma ComponentBehavior: Bound

import QtCore
import "LockGeometry.js" as LockGeometry
import "Motion.js" as Motion
import "Preferences.js" as Preferences
import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Controls as Platform
import QtQuick.Layouts
import QtQuick.VirtualKeyboard
import QtQuick.VirtualKeyboard.Settings
import QtQuick.VirtualKeyboard.Styles
import Uke.Keyboard.Native
import org.kde.plasma.keyboard as PlasmaStyle
import org.kde.kirigami as Kirigami
import org.kde.plasma.keyboard.lib as Breeze

Window {
    id: panel

    property string requestedLocale
    property string plasmaLocale
    readonly property var plasmaPreferences: PlasmaStyle.PlasmaKeyboardSettings.preferences
    readonly property alias inputPanel: keyboard
    readonly property alias modeMenu: keyboardModes.item
    readonly property alias emojiMenu: emojiPicker.item
    readonly property alias languageSelector: languagePicker.item
    readonly property alias clipboardMenu: clipboardPicker.item
    readonly property alias toolsBar: tools.item
    readonly property alias nativeBridge: nativePanel
    // Screen is a Qt Quick wrapper. Track the window and read the actual
    // QScreen so both output changes and refreshRateChanged update motion.
    readonly property real motionRate: liveStatic && panelRate > 0 ? panelRate
        : Motion.rate(screen ? nativePanel.outputForWindow(panel)?.refreshRate : 0)
    property bool typingKeyboard: false
    property bool physicalMouse: false
    property bool staticAvailable: false
    property bool padWithKeyboard: false
    property bool shrinkWithMouse: true
    onPadWithKeyboardChanged: if (keyboardKnown) nativePanel.configurePad(padWithKeyboard)
    function requestStatic() {
        if (!staticAvailable || staticMode || sessionLocked || floatingOpen)
            return
        keyboardModes.close()
        nativePanel.requestStatic()
    }
    property bool keyboardKnown: false
    property bool toolsAllowed: false
    property string prefix
    // Only one Wayland role may present the shared keyboard at a time.
    readonly property bool floatingOpen: detached && !staticMode
    readonly property bool staticMode: staticOutputName.length > 0
    property bool detached: false
    property bool staticTouch: true
    property bool emojiKey: false
    property bool tabletLayout: false
    property int dockPercent: 30
    property int floatPercent: 40
    property int staticPercent: 55
    property int workWidth: 0
    property int workHeight: 0
    property int lockOutputHeight: 0
    property int lockClearance: 0
    readonly property bool split: tabletLayout && dockToolsVisible && !staticMode && !floatingOpen
    readonly property bool touchLayout: !desktopFloating && (!staticMode || staticTouch)
    readonly property var hostWindow: (staticMode ? staticKeyboard.item : floatingWindow) || panel
    readonly property Item popupParent: staticMode && staticKeyboard.item?.leased ? staticKeyboard.item.leaseRoot : hostWindow.contentItem
    readonly property bool blurActive: staticMode ? !!staticKeyboard.item?.backgroundBlurActive
        : floatingOpen ? !!floatingWindow?.backgroundBlurActive : dockBlur.active
    property bool desktopFloating: false
    property bool mirrorTouchpad: false
    property bool sessionLocked: true
    // Start a fresh lock dock below the screen. On unlock KWin may already
    // have hidden it, so let the last frames finish without rewinding.
    onSessionLockedChanged: {
        if (sessionLocked || dockSlide.dragging || dockPresented)
            dockSlide.reset(dockSlide.animate && !dockPresented ? 1 : 0)
    }
    property bool blurBackground: false
    property int backgroundOpacity: 70
    property int keyOpacity: 20
    property bool showWordSuggestions: false
    property bool keyPreview: false
    property bool slideToHide: true
    property bool dockPresented: false
    property bool dockIdle: false
    property bool sleeping: false
    readonly property bool canSleep: dockIdle && !surfaceInUse && !openDockOnFrame && !dockSlide.moving
    onCanSleepChanged: if (!canSleep) sleeping = false
    Timer {
        objectName: "keyboard-deep-sleep"
        interval: 30000
        running: panel.canSleep && !panel.sleeping
        onTriggered: {
            if (!panel.canSleep)
                return
            panel.sleeping = true
            Qt.callLater(() => {
                if (panel.sleeping)
                    nativePanel.reclaimIdleMemory()
            })
        }
    }

    // Keep the editor, input method and locale. Rebuild only the key delegates.
    Binding {
        target: keyboard.keyboard.keyboardLayoutLoader
        property: "active"
        when: panel.sleeping
        value: false
        restoreMode: Binding.RestoreBindingOrValue
    }

    readonly property bool surfaceInUse: dockPresented || staticMode || floatingOpen
    onSurfaceInUseChanged: {
        if (surfaceInUse)
            dockIdle = false
        else
            clearGlideChoices()
        nativePanel.setSurfaceInUse(surfaceInUse)
    }
    property bool showArrows: false
    property bool showTab: false
    property bool terminalEditor: false
    property bool lockPin: false
    readonly property bool pinVisible: sessionLocked && lockPin && shared.visible
    property bool showModifiers: false
    property bool touchCorrection: true
    property bool sarGrip: true
    property bool verticalSpaceCursor: false
    property bool swipeToErase: true
    property bool showNumbers: false
    property bool showHomeEnd: false
    property bool showAlternativeHints: false
    property string dockOutputName: ""
    property int offeredPanel: 0
    function trackDrawer() {
        if (staticMode)
            nativePanel.setPanelDrawerVisible(clipboardPicker.animating)
    }
    property bool showIndicators: false
    property bool statusWifi: true
    property bool statusBluetooth: true
    property bool statusAudio: true
    property int staticLetterSize: 0
    readonly property var actionDeck: staticMode ? staticKeyboard.item?.actionDeck : null
    property int staticTheme: 0
    property bool staticProtection: true
    property bool staticSound: false
    property int staticVolume: 35
    property bool showMedia: false
    property bool mediaButtons: true
    property bool mediaSeek: true
    property bool mediaTitle: true
    readonly property bool speakerReady: !!staticFeedback.item?.ready
    property int staticRefresh: 60
    property int refreshMask: 0
    property int panelRate: 0
    property int staticBrightness: 0
    property int panelLight: 0
    property bool staticAutomatic: false
    property bool lightFailure: false
    function adjustLight(value) {
        if (!staticMode || sessionLocked || panelLight < 1)
            return
        lightFailure = false
        setAppearance("staticAutomatic", value === 0)
        if (value > 0) {
            panelLight = Math.max(1, Math.min(100, Math.round(value)))
            setAppearance("staticBrightness", panelLight)
        }
        nativePanel.setPanelBrightness(value === 0 ? 0 : panelLight)
    }
    readonly property real staticLetterScale: !staticMode ? 1 : [1, 1.25, 1.5][staticLetterSize]
    function showSettings() {
        if (!sessionLocked)
            nativePanel.openSettings(staticMode ? "static" : desktopFloating ? "desktop"
                : floatingOpen ? "display" : "typing")
    }
    // Publish hardware capabilities only, never input or clipboard state.
    readonly property bool canEnterStatic: !sessionLocked && staticAvailable && !staticMode && !floatingOpen
    readonly property bool liveStatic: staticMode && !sessionLocked
    function publishSettingsState() {
        nativePanel.settingsState(canEnterStatic, liveStatic, liveStatic ? panelLight : 0,
            liveStatic && lightFailure, liveStatic ? refreshMask : 0, liveStatic ? panelRate : 0,
            liveStatic && speakerReady)
    }
    onCanEnterStaticChanged: Qt.callLater(publishSettingsState)
    onLiveStaticChanged: Qt.callLater(publishSettingsState)
    onPanelLightChanged: Qt.callLater(publishSettingsState)
    onLightFailureChanged: Qt.callLater(publishSettingsState)
    onRefreshMaskChanged: Qt.callLater(publishSettingsState)
    onPanelRateChanged: Qt.callLater(publishSettingsState)
    onSpeakerReadyChanged: Qt.callLater(publishSettingsState)

    function playStaticKey() {
        if (staticMode && !sessionLocked && staticSound)
            staticFeedback.item?.play()
    }
    function answerOffer(accept) {
        const id = offeredPanel
        offeredPanel = 0
        if (id)
            nativePanel.answerStatic(id, accept && !sessionLocked && !floatingOpen)
    }
    Loader {
        id: approval
        active: panel.offeredPanel !== 0 && !panel.sessionLocked
        onStatusChanged: if (status === Loader.Error) panel.answerOffer(false)
        sourceComponent: Platform.ApplicationWindow {
            id: question
            objectName: "static-keyboard-question"
            property var output: null
            transientParent: null
            width: Math.min(420, (output?.width ?? 480) - 24)
            height: content.implicitHeight + 40
            visible: false
            color: Kirigami.Theme.backgroundColor
            flags: Qt.Dialog | Qt.WindowTitleHint | Qt.WindowCloseButtonHint
            title: qsTr("Static keyboard")
            Shortcut { sequences: [StandardKey.Cancel]; onActivated: panel.answerOffer(false) }
            Component.onCompleted: {
                output = nativePanel.attachStaticOutput(question, "DSI-1")
                if (output)
                    visible = true
                else
                    Qt.callLater(() => panel.answerOffer(false))
            }
            onClosing: panel.answerOffer(false)
            ColumnLayout {
                id: content
                anchors.fill: parent
                anchors.margins: 20
                spacing: Kirigami.Units.largeSpacing
                RowLayout {
                    Layout.fillWidth: true
                    spacing: Kirigami.Units.largeSpacing
                    Kirigami.Icon {
                        source: "input-keyboard"
                        Layout.preferredWidth: Kirigami.Units.iconSizes.large
                        Layout.preferredHeight: Layout.preferredWidth
                    }
                    Platform.Label {
                        text: panel.typingKeyboard ? qsTr("Use this screen as a touchpad while your keyboard is connected?")
                            : qsTr("Use this screen as a keyboard and touchpad?")
                        Layout.fillWidth: true
                        wrapMode: Text.WordWrap
                    }
                }
                RowLayout {
                    Layout.alignment: Qt.AlignRight
                    Platform.Button {
                        objectName: "static-no"
                        text: qsTr("No")
                        onClicked: panel.answerOffer(false)
                    }
                    Platform.Button {
                        objectName: "static-yes"
                        text: qsTr("Yes")
                        highlighted: true
                        onClicked: panel.answerOffer(true)
                    }
                }
            }
        }
    }
    property string staticOutputName: ""
    property bool gamepadActive: false
    property bool privateRequired: false
    property bool privateManual: false
    readonly property bool privateTyping: privateRequired || privateManual
    property bool clipboardAvailable: false
    property bool glideAllowed: false
    property int glideRequest: 0
    property list<string> glideWords
    property int voiceStatus: 0
    readonly property bool voiceAvailable: nativePanel.dictationInstalled()
    readonly property bool voiceBusy: voiceStatus >= 1 && voiceStatus <= 3
    readonly property bool dockToolsVisible: !sessionLocked && keyboardKnown && !typingKeyboard
    property list<string> touchWords
    property bool touchUpdating: false
    readonly property bool touchBar: showWordSuggestions && surfaceInUse && dockToolsVisible && touchLayout
        && glideAllowed && !privateTyping && !terminalEditor && nativePanel.glideSupported(suggestionLocale)
    // Keep the keys stationary between words. Glide alternatives use the same row.
    readonly property int dockToolsHeight: !dockToolsVisible ? 0
        : glide.heldToolsHeight >= 0 ? glide.heldToolsHeight
        : touchBar ? 36 : glideWords.length > 0 ? 32 : 0
    onTouchBarChanged: {
        nativePanel.setTouchSuggestions(touchBar)
        updateSuggestions()
    }
    readonly property int numberRowHeight: dockToolsVisible && showNumbers
        && ["main", "symbols"].includes(keyboard.keyboard.layoutType)
        ? Math.round((shared.height - dockToolsHeight) / 5) : 0
    property list<string> desktopKeycaps
    property bool openDockOnFrame: false
    readonly property bool keyboardNavigation: plasmaPreferences.keyboardNavigationEnabled
        && !sessionLocked && !floatingOpen && staticOutputName.length === 0
        && (typingKeyboard ? toolsAllowed : keyboard.active)
    readonly property bool keyboardSelection: typingKeyboard ? (tools.item?.keyboardSelection ?? -1) >= 0
        : keyboard.keyboard.navigationModeActive
    onKeyboardNavigationChanged: {
        nativePanel.setKeyboardNavigation(keyboardNavigation, keyboardSelection)
        if (!keyboardNavigation) {
            if (tools.item)
                tools.item.keyboardSelection = -1
            if (!gamepadActive)
                keyboard.keyboard.navigationModeActive = false
        }
    }
    onKeyboardSelectionChanged: nativePanel.setKeyboardNavigation(keyboardNavigation, keyboardSelection)
    readonly property var floatingWindow: floatingKeyboard.item
    readonly property string suggestionLocale: VirtualKeyboardSettings.locale || Qt.locale().name
    readonly property var dockOutput: Qt.application.screens.find(output => output && output.name === dockOutputName)
    readonly property var staticOutput: Qt.application.screens.find(output => output && output.name === staticOutputName)
    // KWin can move the lock prompt to another output while the keyboard is open.
    readonly property real dockWidth: !sessionLocked && dockOutput ? dockOutput.width
        : Qt.application.screens.reduce((width, output) => output?.width > 0 ? Math.min(width, output.width) : width, Screen.width)
    readonly property real dockHeight: !sessionLocked && dockOutput ? dockOutput.height
        : Qt.application.screens.reduce((height, output) => output?.height > 0 ? Math.min(height, output.height) : height, Screen.height)

    flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowDoesNotAcceptFocus
           | Qt.BypassWindowManagerHint
    readonly property real availableWidth: !sessionLocked && workWidth > 1 && workWidth < dockWidth
        ? workWidth - 1 : dockWidth
    readonly property real availableHeight: !sessionLocked && workHeight > 0 ? Math.min(dockHeight, workHeight) : dockHeight
    // Use the same logical length in both orientations. The work area
    // only caps the result when space is needed for the editor or pad.
    function dockSize(width, height, percent) {
        return Math.max(150, Math.round(Math.min(width, height) * percent / 100))
    }
    readonly property int dockKeysHeight: sessionLocked
        ? LockGeometry.height(availableHeight, lockOutputHeight, lockClearance)
        : Math.max(1, Math.round(Math.min(availableHeight * 0.55 - mirrorPad.height,
            dockSize(dockWidth, dockHeight, dockPercent))))
    readonly property int desiredWidth: Math.max(1, Math.min(availableWidth,
        sessionLocked || /^(DSI|eDP)/.test(dockOutputName) ? availableWidth : 1920))
    // A zero-sized window would start at Qt's default height.
    readonly property int desiredHeight: staticOutputName.length > 0 ? 0
          : !keyboardKnown ? 1
          : floatingOpen ? 0
          : typingKeyboard ? (tools.item?.implicitHeight ?? 0)
          // KWin needs a mapped surface to report the next presentation.
          // Keep the key layout and input role intact while releasing the
          // full-size backing buffers after the exit animation.
          : dockIdle && !surfaceInUse && !openDockOnFrame && !dockSlide.moving ? 1
          : dockKeysHeight + mirrorPad.height
    width: desiredWidth
    height: desiredHeight
    color: "transparent"
    visible: false

    Settings {
        id: appearance
        category: "Appearance"
    }

    function reloadAppearance() {
        appearance.sync()
        const rate = staticRefresh
        const volume = staticVolume
        const light = staticBrightness
        const automatic = staticAutomatic
        const values = Preferences.appearance((key, fallback) => appearance.value(key, fallback))
        for (const key in values)
            panel[key] = values[key]
        if (liveStatic) {
            if (rate !== staticRefresh && (refreshMask & (1 << [30, 48, 60, 90].indexOf(staticRefresh))))
                nativePanel.setPanelRefresh(staticRefresh)
            if (automatic !== staticAutomatic || light !== staticBrightness)
                adjustLight(staticAutomatic ? 0 : staticBrightness || panelLight)
            if (volume !== staticVolume)
                playStaticKey()
        }
    }

    function setBlur(enabled) {
        setAppearance("blurBackground", enabled)
    }

    function setAppearance(name, value) {
        if (panel[name] === value)
            return
        panel[name] = value
        appearance.setValue(name, value)
        appearance.sync()
    }

    Connections {
        target: panel.plasmaPreferences
        function onEnabledLocalesChanged() { panel.updatePlasmaLocales() }
        function onAutoCapitalizationEnabledChanged() { editor.setAutoCapitalization(panel.plasmaPreferences.autoCapitalizationEnabled) }
    }

    Connections {
        target: PlasmaStyle.Vibration
        function onRequested(durationMs) { nativePanel.vibrate(durationMs) }
    }

    Loader {
        id: keyFeedback
        active: !panel.staticMode && panel.plasmaPreferences.soundEnabled
        source: "KeyFeedback.qml"
    }

    Loader {
        id: staticFeedback
        active: panel.staticMode && !panel.sessionLocked && panel.staticSound
        source: "TabletFeedback.qml"
        Binding {
            target: staticFeedback.item
            property: "level"
            value: panel.staticVolume
            when: !!target
        }
    }

    Connections {
        target: keyboard.keyboard.keyboardInputArea
        // Changing the active key during a glide is not a new press.
        function onPressed(points) {
            for (const point of points) {
                const key = keyboard.keyboard.keyboardInputArea.keyOnPoint(point.x, point.y)
                if (!key || !key.enabled)
                    continue
                if (panel.staticMode)
                    panel.playStaticKey()
                else
                    keyFeedback.item?.play()
            }
        }
    }

    function updatePlasmaLocales() {
        if (requestedLocale.length > 0)
            return
        const available = VirtualKeyboardSettings.availableLocales
        const systemLocale = plasmaLocale || (Qt.locale().name === "C" ? "en_US" : Qt.locale().name)
        const configured = plasmaPreferences.enabledLocales.length > 0
            ? Array.from(plasmaPreferences.enabledLocales) : [systemLocale]
        if (configured.includes("tr_TR") && !configured.includes("tr_TR@f"))
            configured.push("tr_TR@f")
        const active = configured.filter(locale => available.includes(locale))
        VirtualKeyboardSettings.activeLocales = active
        if (active.includes(systemLocale))
            VirtualKeyboardSettings.locale = systemLocale
    }

    Connections {
        target: VirtualKeyboardSettings
        function onAvailableLocalesChanged() { panel.updatePlasmaLocales() }
    }

    BackgroundBlur {
        id: dockBlur
        targetWindow: panel
        nativePanel: panel.nativeBridge
        // KWin clips blur to the dock's input rectangle. At the fourth
        // downsample, QSize rounds an extent below 8 to zero (extent / 16).
        // Keep the one-row input surface while the last pixels slide out.
        readonly property int minimumExtent: 8
        enabled: panel.blurBackground && !panel.sessionLocked && !panel.floatingOpen
            && panel.staticOutputName.length === 0 && panel.width >= minimumExtent
            && panel.height - dockSlide.topInset >= minimumExtent
    }

    DockSlide {
        id: dockSlide
        objectName: "keyboard-slide"
        refreshRate: panel.motionRate
        width: panel.width
        height: panel.height
        animate: !panel.staticMode && !panel.floatingOpen && !panel.typingKeyboard && panel.keyboardKnown
        allowed: animate && (panel.sessionLocked || panel.slideToHide)
        presented: panel.dockPresented
        // KWin uses the input region as the dock geometry. The buffer keeps
        // its full size so touches remain in the same coordinate system.
        readonly property int topInset: Math.max(0, Math.min(height - 1, y))
        onTopInsetChanged: nativePanel.setSlideRegion(width, height, topInset)
        onWidthChanged: if (topInset) nativePanel.setSlideRegion(width, height, topInset)
        onHeightChanged: if (topInset) nativePanel.setSlideRegion(width, height, topInset)
        onArmed: nativePanel.beginSlide()
        onDismissed: animated => {
            if (animated)
                nativePanel.finishSlide()
            else
                nativePanel.dismissDock()
        }
    }

    Rectangle {
        parent: dockSlide
        anchors.fill: parent
        z: -10
        visible: !panel.typingKeyboard || dockBlur.active
        color: Qt.alpha(keyboard.dockStyle?.theme?.keyboardBackgroundColor ?? palette.window,
                        dockBlur.active ? panel.backgroundOpacity / 100 : 1)
    }

    onFrameSwapped: {
        if (openDockOnFrame && !staticMode && !floatingOpen && height > 0) {
            openDockOnFrame = false
            nativePanel.openDock()
        }
    }

    // An explicit null buffer can leave Qt waiting for a frame that KWin
    // will never send. Rebuild the role once, after the new size has settled.
    property bool collapsedForHardware: false
    function collapseForHardware() {
        if (collapsedForHardware || !typingKeyboard || toolsAllowed)
            return
        collapsedForHardware = true
        nativePanel.unmapPanel()
    }

    function resumeHardwareDock() {
        if (!collapsedForHardware || !visible || !keyboardKnown || sessionLocked
                || staticMode || floatingOpen || (typingKeyboard && !toolsAllowed) || height <= 0)
            return
        collapsedForHardware = false
        visible = false
        restorePanel()
    }

    onHeightChanged: {
        if (visible && keyboardKnown && height === 0) {
            if (typingKeyboard && !toolsAllowed)
                collapseForHardware()
            else
                nativePanel.unmapPanel()
        } else if (height > 0 && collapsedForHardware) {
            Qt.callLater(resumeHardwareDock)
        }
    }

    function closePopups() {
        keyboardModes.close()
        if (tools.item)
            tools.item.emojiOpen = false
        emojiPicker.close()
        languagePicker.close()
        clipboardPicker.close()
    }

    function closeTools() {
        closePopups()
        extras.cancelHold()
        extras.clearModifiers()
        glide.cancel()
    }

    function detachDock() {
        // A fading modal popup would follow the shared keyboard onto the new
        // window and intercept its first key. Drop it before changing parents.
        keyboardModes.active = false
        restoreTimer.stop()
        restoreTimer.pending = false
        closeTools()
        openDockOnFrame = false
        panel.visible = false
        nativePanel.unmapPanel()
    }

    function focusEditor() {
        if (nativePanel.bindEditor(hostWindow, editor)) {
            editor.forceActiveFocus()
            if (hostWindow !== panel && touchLayout)
                Qt.inputMethod.show()
        }
    }

    onHostWindowChanged: Qt.callLater(focusEditor)
    onTouchLayoutChanged: Qt.callLater(focusEditor)

    function hideKeyboard() {
        if (staticMode || sessionLocked)
            return
        keyboardModes.close()
        if (floatingOpen)
            leaveFloating(false)
        else
            dockSlide.dismiss()
    }

    function toggleFloating() {
        cancelDictation()
        if (sessionLocked || staticOutputName.length > 0)
            return
        if (floatingOpen) {
            leaveFloating(true)
            return
        }
        if (!keyboardKnown || typingKeyboard || !nativePanel.setFloating(true))
            return
        detachDock()
        detached = true
    }

    function toggleDesktop() {
        cancelDictation()
        if (sessionLocked || staticOutputName.length > 0)
            return
        if (floatingOpen && desktopFloating) {
            leaveFloating(true)
            return
        }
        if (!keyboardKnown || typingKeyboard || !nativePanel.setDesktopInput(true))
            return
        if (!floatingOpen && !nativePanel.setFloating(true)) {
            nativePanel.setDesktopInput(false)
            return
        }
        detachDock()
        desktopFloating = true
        detached = true
    }

    function leaveFloating(restoreDock, immediate = false) {
        if (!floatingOpen)
            return
        cancelDictation()
        languagePicker.close()
        clipboardPicker.close()
        if (!immediate && floatingWindow) {
            closePopups()
            floatingWindow.dismiss(restoreDock)
            return
        }
        openDockOnFrame = restoreDock
        panel.visible = false
        if (desktopFloating)
            nativePanel.setDesktopInput(false)
        closeTools()
        detached = false
        desktopFloating = false
        restorePanel()
    }

    // After a lease is revoked Qt can briefly expose only a placeholder
    // screen. Keep the input-method connection alive while KWin adds outputs.
    Timer {
        id: restoreTimer
        property bool pending: false
        onTriggered: if (pending) panel.tryRestorePanel(interval * 2)
    }

    function outputReady() {
        if (restoreTimer.pending)
            Qt.callLater(retryAfterOutputChange)
    }

    function retryAfterOutputChange() {
        if (restoreTimer.pending)
            restorePanel()
    }

    Connections {
        target: Qt.application
        function onScreensChanged() { panel.outputReady() }
    }
    onScreenChanged: outputReady()
    onDockOutputNameChanged: outputReady()

    function restorePanel() {
        tryRestorePanel(50)
    }

    function tryRestorePanel(delay) {
        restoreTimer.stop()
        restoreTimer.pending = false
        if (staticMode || floatingOpen)
            return
        if (!nativePanel.restoreDockSurface()) {
            // Stop timed attempts after 1.55 s. A new output can arrive
            // arbitrarily late, so remain subscribed without idle polling.
            restoreTimer.pending = true
            if (delay <= 800) {
                restoreTimer.interval = delay
                restoreTimer.start()
            }
            return
        }
        // Recreating a platform window can restore the old desktop size.
        // Reattach both bindings before mapping the dock on the lock screen.
        panel.width = Qt.binding(() => panel.desiredWidth)
        panel.height = Qt.binding(() => panel.desiredHeight)
        // The replacement surface has no input region until the next step of the slide.
        if (dockSlide.topInset > 0)
            nativePanel.setSlideRegion(panel.width, panel.height, dockSlide.topInset)
        nativePanel.setFloating(false)
        panel.visible = true
        if (nativePanel.bindEditor(panel, editor))
            editor.forceActiveFocus()
    }

    function setStaticOutput(name, restoreDock) {
        if (name === staticOutputName)
            return
        if (name.length > 0 && (name !== "lease:DSI-1" || sessionLocked || floatingOpen)) {
            nativePanel.normalKeyboard()
            return
        }
        cancelDictation()
        languagePicker.close()
        clipboardPicker.close()
        panelLight = 0
        lightFailure = false
        if (name.length === 0) {
            panel.visible = false
            closeTools()
            staticOutputName = ""
            openDockOnFrame = restoreDock
            restorePanel()
        } else {
            detachDock()
            staticOutputName = name
        }
    }

    NativePanel {
        id: nativePanel

        onPlasmaLayoutChanged: locale => {
            panel.plasmaLocale = locale
            panel.updatePlasmaLocales()
        }
        onPlasmaPreferencesChanged: plasmaPreferences.reload()
        onDockBuffersIdle: {
            // A queued idle notification can arrive after a reopen.
            if (panel.surfaceInUse || panel.dockIdle || panel.openDockOnFrame || dockSlide.moving)
                return
            const mapped = panel.visible && panel.keyboardKnown && !panel.typingKeyboard && panel.height > 1
            panel.clearWarmSurface()
            panel.dockIdle = true
            // An invisible surface may never receive another frame callback.
            // A resize alone can retain both old buffers until the next tap.
            if (mapped) {
                panel.visible = false
                panel.restorePanel()
            }
        }
        onDockVisibilityChanged: visible => {
            panel.dockPresented = visible
            if (!visible && !panel.staticMode && !panel.floatingOpen)
                panel.closePopups()
        }
        onUkePreferencesChanged: {
            panel.reloadAppearance()
            Qt.callLater(panel.publishSettingsState)
        }
        onNavigationKey: (key, pressed) => {
            if (!panel.keyboardNavigation)
                return
            if (panel.typingKeyboard) {
                if (pressed) {
                    if (key === Qt.Key_Return)
                        tools.item?.chooseSelection()
                    else
                        tools.item?.moveSelection(key === Qt.Key_Left || key === Qt.Key_Up ? -1 : 1)
                }
            } else if (pressed) {
                InputContext.priv.navigationKeyPressed(key, false)
            } else {
                InputContext.priv.navigationKeyReleased(key, false)
            }
        }
        onPhysicalMouseChanged: attached => panel.physicalMouse = attached
        onStaticAvailableChanged: available => panel.staticAvailable = available
        onTypingKeyboardChanged: attached => {
            if (attached)
                panel.leaveFloating(false, true)
            if (panel.typingKeyboard !== attached && panel.staticMode) {
                panel.closePopups()
                clipboardPicker.close()
                panel.cancelDictation()
                panel.clearGlideChoices()
            }
            panel.typingKeyboard = attached
            panel.keyboardKnown = true
            if (attached) {
                emojiPicker.close()
                languagePicker.close()
                if (!panel.staticMode) panel.collapseForHardware()
            }
        }
        onPrivacyContextChanged: (automatic, manual) => {
            panel.privateRequired = automatic
            panel.privateManual = manual
            if (automatic || manual) {
                panel.closeTools()
                panel.cancelDictation()
                panel.clearGlideChoices()
                panel.prefix = ""
                if (tools.item)
                    tools.item.suggestions = []
            }
        }
        onToolsContextChanged: (allowed, word) => {
            panel.prefix = word
            const refresh = allowed && panel.toolsAllowed
            if (tools.item)
                tools.item.emojiOpen = false
            panel.toolsAllowed = allowed
            if (refresh || !panel.typingKeyboard)
                panel.updateSuggestions()
            if (!allowed && panel.typingKeyboard)
                panel.collapseForHardware()
        }
        onSuggestionsReady: (locale, word, words) => {
            if (locale !== panel.suggestionLocale || word !== panel.prefix || panel.privateTyping || panel.sessionLocked)
                return
            if (tools.item && panel.toolsAllowed)
                tools.item.suggestions = words
            else if (panel.touchBar) {
                panel.touchWords = words
                panel.touchUpdating = false
            }
        }
        onFloatingToggleRequested: panel.toggleFloating()
        onDesktopToggleRequested: panel.toggleDesktop()
        onDesktopKeycapsChanged: labels => panel.desktopKeycaps = labels
        onMirrorTouchpadChanged: enabled => panel.mirrorTouchpad = enabled
        onDockOutputChanged: name => panel.dockOutputName = name
        onLockClearanceChanged: (height, clearance) => {
            if (panel.sessionLocked) {
                panel.lockOutputHeight = height
                panel.lockClearance = clearance
            }
        }
        onWorkAreaChanged: (width, height) => {
            panel.workWidth = width
            panel.workHeight = height
        }
        onPanelRefreshChanged: (mask, hz) => {
            if (panel.staticMode && !panel.sessionLocked) {
                panel.refreshMask = mask
                panel.panelRate = hz
            }
        }
        onPanelBrightnessChanged: value => {
            if (!panel.staticMode || panel.sessionLocked)
                return
            if (value < 0) {
                panel.panelLight = -value
                if (panel.staticAutomatic || panel.staticBrightness > 0)
                    panel.adjustLight(panel.staticAutomatic ? 0 : panel.staticBrightness)
            } else if (value === 0) {
                panel.lightFailure = true
                panel.setAppearance("staticAutomatic", false)
            } else if (panel.staticAutomatic) {
                panel.panelLight = value
            }
        }
        onStaticOfferChanged: id => {
            panel.offeredPanel = id
            if (panel.sessionLocked || panel.floatingOpen)
                panel.answerOffer(false)
        }
        onStaticOutputChanged: name => {
            panel.refreshMask = panel.panelRate = 0
            panel.offeredPanel = 0
            panel.setStaticOutput(name, true)
        }
        onGlideContextChanged: allowed => {
            panel.cancelDictation()
            panel.touchWords = []
            panel.glideAllowed = allowed
            if (panel.touchBar)
                panel.updateSuggestions()
            glide.cancel()
            panel.clearGlideChoices()
        }
        onGlideAlternatives: (request, words) => {
            if (request === panel.glideRequest && panel.glideAllowed)
                panel.glideWords = words
        }
        onVoiceStatusChanged: status => {
            panel.voiceStatus = status
            if (status >= 4)
                voiceNotice.restart()
        }
        onGamepadActiveChanged: active => panel.gamepadActive = active
        onGamepadButton: (name, pressed) => {
            if (gamepad.item)
                gamepad.item.input(name, pressed)
        }
        onGamepadReset: {
            if (gamepad.item)
                gamepad.item.reset()
        }
        onTerminalContextChanged: terminal => panel.terminalEditor = terminal
        onClipboardContextChanged: available => {
            // The bridge announces an eligible text editor before the dock is
            // presented. Warm just the layout without fetching any clipboard data.
            if (available && panel.sleeping && panel.dockToolsVisible && !panel.privateTyping)
                panel.sleeping = false
            if (gamepad.item)
                gamepad.item.reset()
            clipboardPicker.close()
            panel.clipboardAvailable = available
        }
        onClipboardLoaded: (request, revision, available, canClear, pinned, previews, hasImages) =>
            clipboardPicker.item?.updateHistory(request, revision, available, canClear, pinned, previews, hasImages)
        onClipboardImages: (request, revision, urls, sizes) =>
            clipboardPicker.item?.updateImages(request, revision, urls, sizes)
        onClipboardFiltered: (request, revision, query, rows, captions) =>
            clipboardPicker.item?.updateMatches(request, revision, query, rows, captions)
        onClipboardPinsSaved: (request, pins) => {
            if (request === clipboardPicker.request)
                clipboardSettings.setValue("pins", JSON.stringify(Array.from(pins)))
        }
        onSessionLockChanged: locked => {
            const enteringLock = locked && !panel.sessionLocked
            const restoreDock = enteringLock && !panel.floatingOpen && panel.staticOutputName.length === 0
                && panel.keyboardKnown && !panel.typingKeyboard
            const lockChanged = panel.sessionLocked !== locked
            if (locked) panel.clearWarmSurface()
            panel.sessionLocked = locked
            if (lockChanged && clipboardSettings.expiryMinutes) panel.applyClipboardExpiry()
            if (locked) panel.answerOffer(false)
            if (!locked) {
                panel.lockOutputHeight = 0
                panel.lockClearance = 0
                if (panel.collapsedForHardware)
                    Qt.callLater(panel.resumeHardwareDock)
                return
            }
            panel.closeTools()
            panel.mirrorTouchpad = false
            panel.clipboardAvailable = false
            glide.cancel()
            panel.clearGlideChoices()
            panel.cancelDictation()
            clipboardPicker.close()
            panel.leaveFloating(false, true)
            panel.setStaticOutput("", false)
            if (restoreDock) {
                panel.visible = false
                panel.restorePanel()
            }
        }
        onRecoverLockDock: {
            if (panel.sessionLocked && !panel.floatingOpen && panel.staticOutputName.length === 0
                    && !panel.typingKeyboard && panel.height > 0) {
                panel.openDockOnFrame = true
                panel.visible = false
                panel.restorePanel()
            }
        }
    }

    Timer {
        id: suggestDelay
        interval: panel.prefix.length === 0 ? 0 : 65
        onTriggered: if (panel.touchBar)
            nativePanel.suggestWords(panel.suggestionLocale, panel.prefix, touchChoices.capacity)
    }

    function updateSuggestions() {
        suggestDelay.stop()
        // Keep the last frame in place until its replacement is ready.
        // Disable stale actions immediately, including during the debounce.
        touchUpdating = touchBar
        if (touchBar)
            suggestDelay.restart()
        else
            touchWords = []
        if (!tools.item)
            return
        tools.item.suggestions = []
        if (toolsAllowed && prefix.length > 0)
            nativePanel.suggestWords(suggestionLocale, prefix, 3)
    }

    function clearGlideChoices() {
        glideRequest = (glideRequest + 1) % 2147483647
        glideWords = []
    }

    function chooseGlide(index) {
        nativePanel.chooseGlide(glideRequest, index)
        clearGlideChoices()
    }

    function toggleDictation() {
        if (voiceStatus === 2) {
            nativePanel.stopVoice()
        } else if (voiceBusy) {
            cancelDictation()
        } else if (voiceAvailable && glideAllowed) {
            clearGlideChoices()
            glide.cancel()
            if (nativePanel.beginVoice(suggestionLocale))
                voiceStatus = 1
        }
    }

    function cancelDictation() {
        if (voiceBusy)
            nativePanel.cancelVoice()
        voiceStatus = 0
        voiceNotice.stop()
    }

    onSuggestionLocaleChanged: {
        touchWords = []
        nativePanel.setDictionaryLocale(suggestionLocale)
        updateSuggestions()
        cancelDictation()
    }

    Timer {
        id: voiceNotice
        interval: 3000
        onTriggered: if (!panel.voiceBusy) panel.voiceStatus = 0
    }

    Connections {
        target: InputContext.inputEngine
        function onVirtualKeyClicked(key, text) {
            panel.clearGlideChoices()
            if (text.length && key !== Qt.Key_Shift && !keyboard.keyboard.symbolMode)
                extras.consumeShift()
        }
    }

    InputTarget {
        id: editor
        // Only the visual deck moves to the offscreen render window.
        // bindEditor activates the host for local Qt input events.
        parent: panel.hostWindow.contentItem
        focus: true
    }

    Item {
        id: shared
        objectName: "shared-keyboard"
        property bool contactInterrupted: false
        readonly property bool joinKeyContacts: !panel.sessionLocked && !panel.privateRequired
        readonly property bool contactSafe: panel.touchCorrection && !panel.sessionLocked && !panel.privateTyping
        // Pass only possible next letters, never editor text, to hit testing.
        readonly property string contactPredictions: {
            if (!contactSafe || !panel.touchBar || panel.touchUpdating || !panel.prefix.length
                || panel.glideWords.length || panel.prefix.length > 64)
                return ""
            const lower = text => panel.suggestionLocale.startsWith("tr_")
                ? text.replace(/I/g, "ı").replace(/İ/g, "i").toLowerCase() : text.toLowerCase()
            const prefix = lower(panel.prefix)
            let result = ""
            for (const word of panel.touchWords.slice(0, 8)) {
                const folded = lower(word)
                if (folded.startsWith(prefix))
                    result += folded.charAt(prefix.length)
            }
            return result
        }
        readonly property bool contactUseSar: panel.sarGrip
        readonly property bool contactSar: contactSafe && contactUseSar && panel.surfaceInUse && !panel.typingKeyboard
        readonly property string contactContext: [panel.suggestionLocale, keyboard.keyboard.layoutType,
            panel.split, panel.floatingOpen, panel.staticMode].join("/")
        readonly property Item keySurface: !panel.floatingWindow?.resizing
            && !panel.floatingWindow?.dismissing
            && !keyboardModes.showing && !clipboardPicker.showing
            && !emojiPicker.showing && !languagePicker.showing && !extras.choosing
            ? keyboard.keyboard.keyboardLayoutLoader : null
        readonly property Item contactLayout: contactSafe ? keySurface : null
        readonly property Item floatingKeys: panel.floatingOpen && !panel.privateTyping ? keySurface : null
        Component.onCompleted: nativePanel.watchKeyContacts?.(shared)
        parent: panel.touchLayout && panel.hostWindow !== panel ? panel.hostWindow.keyboardHost : panel.contentItem
        visible: panel.touchLayout && !panel.typingKeyboard
        width: parent.width
        y: parent === panel.contentItem ? dockSlide.y + dockSlide.gripHeight : 0
        height: parent === panel.contentItem ? Math.max(1, panel.dockKeysHeight - dockSlide.gripHeight) : parent.height
    }

    // The same lock surface keeps its clearance and focus in both layouts.
    // Each digit goes directly to the focused field. Only the layout persists.
    Loader {
        parent: shared
        active: panel.pinVisible
        anchors.centerIn: parent
        width: Math.min(parent.width, Math.round(parent.height * 2.1))
        height: parent.height
        sourceComponent: Item {
            id: pin
            objectName: "lock-pin-pad"
            Repeater {
                model: ["1", "2", "3", "4", "5", "6", "7", "8", "9", "ABC", "0", "erase", "enter"]
                delegate: PanelKey {
                    required property int index
                    required property string modelData
                    objectName: "lock-pin-" + modelData
                    readonly property int column: index >= 11 ? 3 : index % 3
                    readonly property int row: index >= 11 ? (index - 11) * 2 : Math.floor(index / 3)
                    x: Math.round(pin.width * column / 4)
                    y: Math.round(pin.height * row / 4)
                    width: Math.round(pin.width * (column + (modelData === "0" ? 2 : 1)) / 4) - x
                    height: Math.round(pin.height * (row + (index >= 11 ? 2 : 1)) / 4) - y
                    text: modelData
                    Accessible.name: modelData === "ABC" ? qsTr("Show full keyboard")
                        : modelData === "erase" ? qsTr("Backspace")
                        : modelData === "enter" ? qsTr("Enter") : modelData
                    panelDelegate: modelData === "erase" ? eraseStyle
                        : modelData === "enter" ? returnStyle
                        : compactStyle
                    onPressed: if (modelData !== "ABC") nativePanel.beginKey()
                    onCanceled: nativePanel.cancelKey()
                    onClicked: {
                        if (!panel.pinVisible)
                            return
                        if (modelData === "ABC")
                            panel.setAppearance("lockPin", false)
                        else if (modelData === "erase" || modelData === "enter") {
                            nativePanel.navigateEditor(modelData === "erase" ? Qt.Key_Backspace : Qt.Key_Return, 1)
                            nativePanel.cancelKey()
                        } else
                            nativePanel.typeText(modelData)
                    }
                }
            }
        }
    }

    InputPanel {
        id: keyboard
        parent: shared
        visible: !panel.pinVisible
        readonly property var dockStyle: keyboard.keyboard.style
        readonly property var wordList: keyboard.keyboard.children.find(c => c.objectName === "wordCandidateView") ?? null
        readonly property int keyHeight: Math.max(1, shared.height - panel.dockToolsHeight - panel.numberRowHeight)
        width: shared.width
        y: panel.dockToolsHeight + panel.numberRowHeight
        externalLanguageSwitchEnabled: true
        onExternalLanguageSwitch: (locales, currentIndex) => languagePicker.obtain()?.present(locales, currentIndex, extras.languageKey)
        onActiveChanged: {
            if (!active) {
                keyboardModes.close()
                extras.clearModifiers()
                languagePicker.close()
                panel.clearGlideChoices()
                panel.cancelDictation()
            }
        }
    }

    Binding {
        target: keyboard.dockStyle
        property: "keyboardDesignWidth"
        value: Math.max(1, keyboard.width) * (keyboard.dockStyle?.keyboardDesignHeight ?? 700) / keyboard.keyHeight
        when: !!keyboard.dockStyle
    }

    Binding {
        target: keyboard.dockStyle
        property: "keyboardRelativeLeftMargin"
        value: 6 / Math.max(1, keyboard.dockStyle?.keyboardDesignWidth ?? 1)
        when: !!keyboard.dockStyle && !panel.sessionLocked
    }

    Binding {
        target: keyboard.dockStyle
        property: "keyboardRelativeTopMargin"
        value: 0
        when: !!keyboard.dockStyle && panel.numberRowHeight > 0
    }

    Binding {
        target: keyboard.dockStyle
        property: "keyboardRelativeBottomMargin"
        value: 0
        when: !!keyboard.dockStyle && panel.sessionLocked
    }

    KeyboardExtras {
        id: extras
        keyboard: panel.inputPanel.keyboard
        nativePanel: panel.nativeBridge
        normalMode: panel.dockToolsVisible && shared.visible && (panel.inputPanel.active || panel.hostWindow !== panel)
        parent: shared
        anchors.fill: parent
        split: panel.split
        privateTyping: panel.privateTyping
        clipboardAvailable: panel.clipboardAvailable && !panel.privateTyping
        emojiKey: panel.emojiKey
        previewCap: preview.activeCap
        holdEnabled: panel.plasmaPreferences.diacriticsPopupEnabled
        holdDelay: panel.plasmaPreferences.diacriticsHoldThresholdMs
        onClipboardRequested: panel.showClipboard()
        onEmojiRequested: key => {
            const popup = emojiPicker.obtain()
            popup?.placeAt(key)
            popup?.open()
        }
        onLanguageRequested: key => {
            const locales = Array.from(VirtualKeyboardSettings.activeLocales)
            languagePicker.obtain()?.present(locales, locales.indexOf(panel.suggestionLocale), key)
        }
        numberStrip: panel.numberRowHeight > 0
        showArrows: panel.showArrows
        labelStyle: compactStyle
        offerPin: panel.sessionLocked && !panel.pinVisible
        onPinRequested: panel.setAppearance("lockPin", true)
        showTab: panel.showTab && !panel.staticMode && !panel.floatingOpen
        terminalEditor: panel.terminalEditor && !panel.sessionLocked && !panel.privateTyping
            && panel.touchLayout
        showModifiers: panel.showModifiers
        showHints: panel.showAlternativeHints && panel.plasmaPreferences.diacriticsPopupEnabled
        blurred: panel.blurActive
        keyOpacity: panel.keyOpacity / 100
    }

    KeyPreview {
        id: preview
        objectName: "keyboard-key-preview"
        parent: shared
        anchors.fill: parent
        z: 5
        keyboard: panel.inputPanel.keyboard
        permitted: panel.keyPreview && !panel.privateTyping && panel.dockToolsVisible && panel.clipboardAvailable
            && !extras.choosing && !glide.tracking && !dockSlide.moving
    }

    Loader {
        id: numbers
        z: -1
        parent: shared
        x: keyboard.x + keyboard.keyboard.keyboardLayoutLoader.x
        y: panel.dockToolsHeight
        width: keyboard.keyboard.keyboardLayoutLoader.width
        height: panel.numberRowHeight
        active: height > 0
        sourceComponent: Item {
            id: numberStrip
            objectName: "normal-number-row"
            readonly property int gap: panel.split ? Math.round(width * 0.32) : 0
            readonly property int splitIndex: panel.showHomeEnd ? 7 : 6
            readonly property real unit: (width - gap) / (panel.showHomeEnd ? 15 : 12)

            function edge(index) {
                return Math.round(unit * (index <= 12 ? index : 12 + 1.5 * (index - 12)))
            }
            Repeater {
                model: ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "*", "-"]
                delegate: PanelKey {
                    panelDelegate: keyboard.dockStyle.keyPanel
                    required property string modelData
                    required property int index
                    objectName: "normal-number-" + modelData
                    x: numberStrip.edge(index) + (index >= numberStrip.splitIndex ? numberStrip.gap : 0)
                    width: numberStrip.edge(index + 1) - numberStrip.edge(index)
                    height: numberStrip.height
                    down: numberTouch.pressed
                    text: modelData
                    blurred: extras.blurred
                    keyOpacity: extras.keyOpacity
                    hint: extras.showHints ? extras.symbols[modelData] || "" : ""
                    MouseArea {
                        id: numberTouch
                        anchors.fill: parent
                        pressAndHoldInterval: extras.holdDelay
                        onPressed: {
                            panel.playStaticKey()
                            nativePanel.beginKey()
                            preview.numberKey = parent
                        }
                        onPressAndHold: mouse => {
                            if (extras.holdEnabled) {
                                extras.holdPosition = Qt.point(mouse.x, mouse.y)
                                extras.showChoices(parent, parent.text)
                            }
                        }
                        onPositionChanged: mouse => extras.dragChoice(numberTouch, mouse.x, mouse.y)
                        onReleased: {
                            if (preview.numberKey === parent)
                                preview.numberKey = null
                            if (extras.choosing)
                                extras.commitChoice()
                            else if (containsMouse)
                                extras.activateKey(0, parent.text)
                            else
                                nativePanel.cancelKey()
                        }
                        onCanceled: {
                            if (preview.numberKey === parent)
                                preview.numberKey = null
                            extras.cancelHold()
                            nativePanel.cancelKey()
                        }
                    }
                }
            }
            Repeater {
                model: panel.showHomeEnd ? [Qt.Key_Home, Qt.Key_End] : []
                delegate: PanelKey {
                    panelDelegate: compactStyle
                    required property int modelData
                    objectName: "normal-navigation-" + modelData
                    required property int index
                    x: numberStrip.edge(12 + index) + numberStrip.gap
                    width: numberStrip.edge(13 + index) - numberStrip.edge(12 + index)
                    height: numberStrip.height
                    autoRepeat: true
                    text: modelData === Qt.Key_Home ? qsTr("Home") : qsTr("End")
                    blurred: extras.blurred
                    keyOpacity: extras.keyOpacity
                    onPressed: { panel.playStaticKey(); nativePanel.beginKey() }
                    onClicked: extras.activateKey(modelData, "")
                    onCanceled: nativePanel.cancelKey()
                }
            }
        }
    }

    component SymbolPanel: Breeze.BreezeKeyPanel {
        id: symbolPanel
        required property url symbol
        property bool latched: false
        Item {
            KeyboardIcon {
                anchors.centerIn: parent
                width: Math.min(36, parent.width * 0.64, parent.height * 0.55)
                height: width
                fallback: symbolPanel.symbol
                color: symbolPanel.latched ? palette.highlight : palette.buttonText
                opacity: symbolPanel.control?.enabled ? 1 : 0.4
            }
        }
    }

    Component {
        id: compactStyle
        Breeze.BreezeKeyPanel {
            id: compact
            Item {
                opacity: compact.control?.enabled ? 1 : 0.4
                Text {
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.rightMargin: Math.round(parent.width * 0.07)
                    text: compact.control?.smallText ?? ""
                    visible: compact.control?.smallTextVisible ?? false
                    color: palette.buttonText
                    opacity: 0.84
                    font.pixelSize: Math.max(7, Math.min(16, parent.height * 0.22, parent.width * 0.25))
                }
                Text {
                    anchors.centerIn: parent
                    anchors.verticalCenterOffset: compact.control?.smallTextVisible ? parent.height * 0.08 : 0
                    text: compact.control?.displayText ?? ""
                    color: palette.buttonText
                    font.weight: Font.Light
                    font.capitalization: compact.control?.uppercased ? Font.AllUppercase : Font.MixedCase
                    font.pixelSize: Math.max(9, Math.min(44 * panel.staticLetterScale, parent.height * 0.44 * panel.staticLetterScale, parent.width * (text.length > 1 ? 1.32 / text.length : Math.min(0.86, 0.66 * panel.staticLetterScale))))
                }
            }
        }
    }
    Binding {
        target: keyboard.dockStyle
        property: "keyPanel"
        value: compactStyle
        when: !!target && (panel.split || panel.staticMode || panel.floatingOpen)
    }

    Component { id: eraseStyle; SymbolPanel { symbol: "icons/backspace.svg" } }
    Component { id: languageStyle; SymbolPanel { symbol: "icons/globe.svg" } }
    Component { id: returnStyle; SymbolPanel { symbol: "icons/enter.svg" } }
    Component {
        id: shiftStyle
        SymbolPanel {
            symbol: InputContext.capsLockActive ? "icons/caps-lock.svg" : "icons/shift.svg"
            latched: InputContext.shiftActive || InputContext.capsLockActive
        }
    }

    Binding { target: keyboard.dockStyle; property: "shiftKeyPanel"; value: shiftStyle; when: !!target }
    Binding { target: keyboard.dockStyle; property: "languageKeyPanel"; value: languageStyle; when: !!target }
    Binding { target: keyboard.dockStyle; property: "backspaceKeyPanel"; value: eraseStyle; when: !!target }
    Binding { target: keyboard.dockStyle; property: "enterKeyPanel"; value: returnStyle; when: !!target }

    Binding {
        target: keyboard.dockStyle
        property: "hideKeyPanel"
        value: hideKeyStyle
        when: !!keyboard.dockStyle
    }

    Component {
        id: hideKeyStyle

        KeyPanel {
            id: hideKey
            visible: !panel.staticMode && !panel.sessionLocked
            Binding {
                target: hideKey.control ?? null
                property: "visible"
                value: false
                when: (panel.staticMode || panel.sessionLocked) && !!target
                restoreMode: Binding.RestoreBindingOrValue
            }
            Binding {
                target: hideKey.control ?? null
                property: "enabled"
                value: false
                when: (panel.staticMode || panel.sessionLocked) && !!target
                restoreMode: Binding.RestoreBindingOrValue
            }
            readonly property bool highlighted: hitTarget.pressed || (control && control.active)
            readonly property color iconColor: highlighted ? palette.highlightedText : palette.buttonText

            Rectangle {
                anchors.fill: parent
                anchors.margins: Math.max(1, Math.round(parent.height * 0.045))
                radius: Math.max(2, Math.round(parent.height * 0.045))
                color: Qt.alpha(hideKey.highlighted ? hitTarget.palette.highlight : Qt.lighter(hitTarget.palette.window, 1.12),
                                extras.blurred ? extras.keyOpacity : 1)
            }

            KeyboardIcon {
                anchors.centerIn: parent
                width: Math.min(29, Math.floor(parent.height * 0.52), Math.floor(parent.width * 0.62))
                height: width
                objectName: "keyboard-hide-icon"
                fallback: "icons/keyboard-hide.svg"
                color: hideKey.iconColor
            }

            // The stock input area overlays the layout and handles all other keys.
            // Keep this target above it and follow the real Hide key's geometry.
            Controls.Control {
                id: hitTarget
                objectName: "hide-keyboard"
                parent: keyboard.keyboard.keyboardInputArea.parent
                readonly property point origin: {
                    const root = keyboard.keyboard
                    let x = 0
                    let y = 0
                    // Track the layout positions as the keyboard changes size or locale.
                    for (let item = hideKey; item && item !== root; item = item.parent) {
                        x += item.x
                        y += item.y
                    }
                    for (let item = parent; item && item !== root; item = item.parent) {
                        x -= item.x
                        y -= item.y
                    }
                    return Qt.point(x, y)
                }
                readonly property bool pressed: hidePress.armed
                x: origin.x
                y: origin.y
                width: hideKey.width
                height: hideKey.height
                z: 2
                visible: !panel.staticMode && !panel.sessionLocked && hideKey.visible
                enabled: !panel.staticMode && !panel.sessionLocked && !!hideKey.control && hideKey.control.enabled
                focusPolicy: Qt.NoFocus
                Accessible.role: Accessible.Button
                Accessible.name: qsTr("Hide keyboard")
                Accessible.onPressAction: panel.hideKeyboard()

                MultiPointTouchArea {
                    id: hidePress
                    property bool armed: false
                    anchors.fill: parent
                    mouseEnabled: true
                    minimumTouchPoints: 1
                    maximumTouchPoints: 1
                    onPressed: {
                        armed = true
                        if (panel.dockToolsVisible)
                            holdForModes.restart()
                    }
                    onGestureStarted: gesture => gesture.grab()
                    onUpdated: points => {
                        if (!contains(Qt.point(points[0].x, points[0].y)))
                            disarm()
                    }
                    onReleased: {
                        const hide = armed
                        disarm()
                        if (hide)
                            panel.hideKeyboard()
                    }
                    onCanceled: disarm()

                    function disarm() {
                        armed = false
                        holdForModes.stop()
                    }
                }

                Timer {
                    id: holdForModes
                    interval: 550
                    onTriggered: {
                        if (!hidePress.armed || !panel.dockToolsVisible)
                            return
                        hidePress.armed = false
                        keyboardModes.obtain()?.present(hitTarget)
                    }
                }
            }

            Connections {
                target: hideKey.control
                function onClicked() { panel.hideKeyboard() }
            }
        }
    }

    Binding {
        target: keyboard.keyboard
        property: "pressAndHoldDelay"
        value: plasmaPreferences.diacriticsPopupEnabled ? plasmaPreferences.diacriticsHoldThresholdMs + (extras.normalMode ? 100 : 0) : 2147483647
    }

    // The same Breeze singleton also serves docked and lock surfaces.
    // These overrides must be reversible when the DSI lease ends.
    readonly property bool overrideBreeze: staticMode && !sessionLocked && staticTheme !== 0 && !!staticKeyboard.item
    readonly property var staticPalette: staticKeyboard.item?.deckPalette ?? palette
    Binding { target: keyboard.dockStyle?.theme ?? null; property: "primaryColor"; when: panel.overrideBreeze && !!target; value: panel.staticPalette.window }
    Binding { target: keyboard.dockStyle?.theme ?? null; property: "secondaryColor"; when: panel.overrideBreeze && !!target; value: panel.staticPalette.window }
    Binding { target: keyboard.dockStyle?.theme ?? null; property: "textOnPrimaryColor"; when: panel.overrideBreeze && !!target; value: panel.staticPalette.windowText }
    Binding { target: keyboard.dockStyle?.theme ?? null; property: "textOnSecondaryColor"; when: panel.overrideBreeze && !!target; value: panel.staticPalette.windowText }
    Binding { target: keyboard.dockStyle?.theme ?? null; property: "primaryLightColor"; when: panel.overrideBreeze && !!target; value: panel.staticPalette.button }

    // Qt keeps the candidate ListView alive over the first key row even
    // with an empty model. Restore the style when candidates actually exist.
    Binding {
        target: keyboard.dockStyle
        property: "selectionListBackground"
        when: !!target && !!keyboard.wordList && keyboard.wordList.count === 0
        value: transparentKeyboardBackground
        restoreMode: Binding.RestoreBindingOrValue
    }

    // Let the panel tint show through the active Qt Virtual Keyboard style.
    Binding {
        target: keyboard.dockStyle
        property: "keyboardBackground"
        value: transparentKeyboardBackground
        when: !!keyboard.dockStyle
        restoreMode: Binding.RestoreBindingOrValue
    }

    Component {
        id: transparentKeyboardBackground
        Item {}
    }

    GlideGesture {
        id: glide
        parent: keyboard.keyboard.keyboardInputArea
        keyboard: panel.inputPanel.keyboard
        nativePanel: panel.nativeBridge
        locale: panel.suggestionLocale
        request: panel.glideRequest
        accent: Kirigami.Theme.highlightColor
        enabled: !extras.choosing && keyboard.active && keyboard.visible && !panel.gamepadActive && !panel.voiceBusy
            && !languagePicker.showing && !clipboardPicker.showing && !keyboardModes.showing
            && !extras.control && !extras.alt
        glideEnabled: !panel.privateTyping && panel.glideAllowed && nativePanel.glideSupported(locale)
        cursorEnabled: panel.dockToolsVisible
        verticalCursor: panel.verticalSpaceCursor
        eraseEnabled: panel.swipeToErase && !panel.privateTyping
        interrupted: shared.contactInterrupted
        // A late result or clearing the last alternatives must not resize
        // the keys under the finger and cancel the next word.
        property int heldToolsHeight: -1
        onTouchIdChanged: heldToolsHeight = touchId >= 0 ? panel.dockToolsHeight : -1
        onStarted: panel.clearGlideChoices()
        onLocaleChanged: panel.clearGlideChoices()
    }

    TouchSuggestions {
        id: touchChoices
        parent: shared
        anchors.left: parent.left
        anchors.right: parent.right
        height: panel.dockToolsHeight
        objectName: "touch-suggestion-bar"
        visible: panel.touchBar && !clipboardPicker.showing && panel.glideWords.length === 0
        words: visible ? panel.touchWords : []
        updating: panel.touchUpdating
        onCapacityChanged: if (panel.touchBar) panel.updateSuggestions()
        onEntryPressed: nativePanel.beginToolKey(panel.prefix)
        onEntryCanceled: nativePanel.cancelKey()
        onChosen: word => nativePanel.chooseToolText(word)
    }

    GlideChoices {
        anchors.left: parent.left
        parent: shared
        anchors.right: parent.right
        height: panel.dockToolsHeight
        words: panel.glideWords
        visible: panel.dockToolsVisible && !clipboardPicker.showing && panel.glideWords.length > 0
        onChosen: index => panel.chooseGlide(index)
    }

    // A sourceComponent still resolves its entire type tree at startup.
    // Load the URL and its required bindings together, only while in use.
    component OptionalSurface: Loader {
        required property url file
        required property var initialProperties
        // An initially active Loader does not emit activeChanged.
        Component.onCompleted: if (active && !source.toString()) setSource(file, initialProperties())
        onActiveChanged: {
            if (active)
                setSource(file, initialProperties())
            else
                source = ""
        }
    }

    OptionalSurface {
        id: mirrorPad
        objectName: "mirror-pad-loader"
        parent: dockSlide
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.topMargin: panel.dockKeysHeight
        height: active ? Math.max(65, Math.min(130, panel.dockHeight * 0.15)) : 0
        active: !panel.staticMode && panel.mirrorTouchpad && !panel.sessionLocked && !panel.floatingOpen && !panel.typingKeyboard
        visible: active
        file: "DesktopTouchpad.qml"
        initialProperties: () => ({ nativePanel: panel.nativeBridge })
    }

    // The first click must open the popup synchronously. Keep it alive
    // through its exit transition, including an immediate reopen.
    component PopupSlot: Loader {
        active: false
        readonly property bool showing: !!item?.visible
        property bool animating: false
        onAnimatingChanged: panel.trackDrawer()
        property url file
        property var initialProperties
        function obtain() {
            if (!active && file.toString())
                setSource(file, initialProperties())
            active = true
            return item
        }
        function close() { item?.close() }
        function release() {
            if (!showing) {
                active = false
                if (file.toString())
                    source = ""
            }
        }
        onLoaded: item.closed.connect(() => Qt.callLater(release))
    }

    // Compile the common surface for Float and PC while the user chooses.
    // The loader uses the same URL and engine cache, without creating a window here.
    property var warmSurface: null
    function prepareSurface() {
        if (!warmSurface && dockToolsVisible && !privateTyping && !floatingOpen && !staticMode && !sleeping)
            warmSurface = Qt.createComponent(floatingKeyboard.file, Component.Asynchronous, panel)
    }
    function clearWarmSurface() {
        if (warmSurface) {
            warmSurface.destroy()
            warmSurface = null
        }
    }
    onPrivateTypingChanged: if (privateTyping) clearWarmSurface()

    PopupSlot {
        id: keyboardModes
        onShowingChanged: if (!showing) panel.clearWarmSurface()
        sourceComponent: KeyboardPopup {
            id: menu
            onAboutToShow: panel.prepareSurface()
            objectName: "keyboard-mode-menu"
            parent: panel.popupParent
            width: Math.min(Kirigami.Units.gridUnit * 22, parent.width - 2 * padding)
            property Item sourceKey

            function present(key) {
                sourceKey = key
                placeAt(key)
                open()
            }

            contentItem: ColumnLayout {
                spacing: Kirigami.Units.smallSpacing
                RowLayout {
                    spacing: Kirigami.Units.smallSpacing
                    ModeAction {
                        objectName: "open-floating-keyboard"
                        visible: !panel.staticMode
                        text: panel.floatingOpen ? qsTr("Dock") : qsTr("Float")
                        icon.name: "window-restore"
                        icon.source: "icons/keyboard-float.svg"
                        onClicked: panel.toggleFloating()
                    }
                    ModeAction {
                        objectName: "open-pc-keyboard"
                        text: panel.staticMode && !panel.staticTouch ? qsTr("Touch") : qsTr("PC")
                        icon.name: "input-keyboard"
                        icon.source: "icons/keyboard-pc.svg"
                        onClicked: panel.staticMode ? panel.setAppearance("staticTouch", !panel.staticTouch)
                            : nativePanel.requestDesktopMode()
                    }
                    ModeAction {
                        objectName: "voice-keyboard"
                        text: panel.voiceBusy ? qsTr("Stop") : qsTr("Voice")
                        enabled: panel.voiceAvailable && panel.glideAllowed
                        icon.name: "audio-input-microphone"
                        onClicked: panel.toggleDictation()
                    }
                    ModeAction {
                        objectName: "toggle-keyboard-background-blur"
                        text: qsTr("Blur")
                        icon.name: "preferences-desktop-effects"
                        checkable: true
                        checked: panel.blurBackground
                        onClicked: panel.setBlur(checked)
                    }
                }
                RowLayout {
                    Layout.fillWidth: true
                    Controls.ToolButton {
                        objectName: "tablet-layout"
                        visible: !panel.floatingOpen && !panel.staticMode
                        text: qsTr("Split")
                        checkable: true
                        checked: panel.tabletLayout
                        focusPolicy: Qt.NoFocus
                        onClicked: panel.setAppearance("tabletLayout", checked)
                    }
                    Controls.ToolButton {
                        objectName: "request-static-mode"
                        visible: panel.staticAvailable && !panel.staticMode && !panel.floatingOpen
                        // Use the toolbar glyph at all scales, including on high-DPI displays.
                        icon.name: !visible ? "" : nativePanel.hasThemeIcon("input-touchpad-symbolic")
                            ? "input-touchpad-symbolic" : "input-touchpad"
                        Accessible.name: qsTr("Static keyboard")
                        Controls.ToolTip.text: Accessible.name
                        Controls.ToolTip.visible: hovered || down
                        focusPolicy: Qt.NoFocus
                        onClicked: panel.requestStatic()
                    }
                    Controls.ToolButton {
                        objectName: "private-typing-toggle"
                        icon.name: "object-locked"
                        icon.source: "icons/private-typing.svg"
                        checked: panel.privateTyping
                        enabled: !panel.privateRequired && (panel.clipboardAvailable || panel.privateManual)
                        focusPolicy: Qt.NoFocus
                        Accessible.name: qsTr("Private typing in this field")
                        Controls.ToolTip.text: Accessible.name
                        Controls.ToolTip.visible: hovered || down
                        onClicked: {
                            if (nativePanel.setPrivateTyping(!panel.privateManual))
                                menu.close()
                        }
                    }
                    Item { Layout.fillWidth: true }
                    StatusGroup {
                        visible: panel.showIndicators && !panel.staticMode && !panel.sessionLocked && !panel.privateTyping
                        preferences: panel
                        surface: panel.popupParent
                    }
                    Controls.ToolButton {
                        objectName: "open-keyboard-options"
                        icon.name: "configure"
                        icon.source: "icons/settings.svg"
                        Accessible.name: qsTr("Keyboard settings")
                        display: Controls.AbstractButton.IconOnly
                        focusPolicy: Qt.NoFocus
                        onClicked: {
                            menu.close()
                            panel.showSettings()
                        }
                    }
                }
            }
        }
    }

    component ModeAction: Controls.ToolButton {
        Layout.fillWidth: true
        Layout.preferredWidth: 1
        display: Controls.AbstractButton.TextUnderIcon
        focusPolicy: Qt.NoFocus
        onClicked: keyboardModes.close()
    }

    PopupSlot {
        id: emojiPicker
        sourceComponent: KeyboardPopup {
            objectName: "emoji-picker"
            parent: panel.popupParent
            width: Math.max(0, Math.min(parent.width - 2 * padding, 404))
            height: Math.max(0, Math.min(parent.height - 2 * padding, 236))
            contentItem: EmojiView {
                active: emojiPicker.showing && panel.dockToolsVisible
                onEntryPressed: nativePanel.beginKey()
                onEntryCanceled: nativePanel.cancelKey()
                onChosen: glyph => {
                    nativePanel.typeText(glyph)
                    emojiPicker.close()
                }
            }
        }
    }

    OptionalSurface {
        id: floatingKeyboard
        active: panel.floatingOpen
        // Defer destroying the window until the shared keyboard has moved home.
        onStatusChanged: {
            if (status === Loader.Error)
                panel.leaveFloating(true, true)
        }
        file: "FloatingKeyboard.qml"
        initialProperties: () => ({
            nativePanel: panel.nativeBridge,
            privateTyping: Qt.binding(() => panel.privateTyping),
            heightPercent: Qt.binding(() => panel.floatPercent),
            keyboardScreen: Qt.binding(() => panel.screen),
            desktop: Qt.binding(() => panel.desktopFloating),
            popupOpen: Qt.binding(() => keyboardModes.showing || clipboardPicker.showing
                || languagePicker.showing || emojiPicker.showing || extras.choosing),
            touchCorrection: Qt.binding(() => panel.touchCorrection && !panel.sessionLocked && !panel.privateTyping),
            sarGrip: Qt.binding(() => panel.sarGrip),
            keycaps: Qt.binding(() => panel.desktopKeycaps),
            blurEnabled: Qt.binding(() => panel.blurBackground && !panel.sessionLocked),
            blurOpacity: Qt.binding(() => panel.backgroundOpacity / 100),
            visible: Qt.binding(() => panel.floatingOpen)
        })
        onLoaded: {
            item.optionsRequested.connect(key => keyboardModes.obtain()?.present(key))
            item.settingsRequested.connect(() => panel.showSettings())
            item.dockRequested.connect(() => panel.leaveFloating(true))
            item.dismissed.connect(restoreDock => panel.leaveFloating(restoreDock, true))
        }
    }

    OptionalSurface {
        id: staticKeyboard
        objectName: "static-keyboard-loader"
        active: panel.staticOutputName === "lease:DSI-1" && !panel.sessionLocked
        onStatusChanged: if (status === Loader.Error) nativePanel.normalKeyboard()
        file: "StaticKeyboard.qml"
        initialProperties: () => ({
            preferences: panel,
            nativePanel: panel.nativeBridge,
            privateTyping: Qt.binding(() => panel.privateTyping),
            leased: Qt.binding(() => panel.staticOutputName === "lease:DSI-1"),
            tabletScreen: Qt.binding(() => panel.staticOutput ?? null),
            touchLayout: Qt.binding(() => panel.staticTouch),
            letterScale: Qt.binding(() => panel.staticLetterScale),
            keyboardFraction: Qt.binding(() => panel.staticPercent / 100),
            clipboardAvailable: Qt.binding(() => panel.clipboardAvailable && !panel.sessionLocked && !panel.privateTyping),
            keycaps: Qt.binding(() => panel.desktopKeycaps),
            blurEnabled: Qt.binding(() => panel.blurBackground),
            blurOpacity: Qt.binding(() => panel.backgroundOpacity / 100)
        })
        onLoaded: {
            item.settingsRequested.connect(() => panel.showSettings())
            item.clipboardRequested.connect(() => panel.showClipboard())
            item.shareRequested.connect(percent => panel.setAppearance("staticPercent", percent))
            item.layoutRequested.connect(() => panel.setAppearance("staticTouch", !panel.staticTouch))
            item.optionsRequested.connect(key => keyboardModes.obtain()?.present(key))
            item.normalRequested.connect(() => nativePanel.normalKeyboard())
        }
    }

    OptionalSurface {
        id: tools
        anchors.fill: parent
        active: panel.typingKeyboard && panel.toolsAllowed && !panel.sessionLocked && !panel.staticMode
        file: "SuggestionBar.qml"
        initialProperties: () => ({
            offerPad: Qt.binding(() => panel.staticAvailable),
            translucentBackground: Qt.binding(() => dockBlur.active)
        })
        onLoaded: {
            const bar = item
            bar.padRequested.connect(() => panel.requestStatic())
            bar.entryPressed.connect(() => nativePanel.beginToolKey(bar.emojiOpen ? "" : panel.prefix))
            bar.entryCanceled.connect(() => nativePanel.cancelKey())
            bar.candidateChosen.connect(index => nativePanel.chooseToolText(bar.suggestions[index]))
            bar.emojiChosen.connect(emoji => nativePanel.chooseToolText(emoji))
            panel.updateSuggestions()
        }
    }

    PopupSlot {
        id: languagePicker
        file: "LanguagePicker.qml"
        initialProperties: () => ({ parent: Qt.binding(() => panel.popupParent) })
        onLoaded: {
            item.openedChanged.connect(() => { if (item?.opened) panel.cancelDictation() })
            item.chosen.connect(locale => {
                VirtualKeyboardSettings.locale = locale
                if (panel.requestedLocale.length === 0)
                    nativePanel.selectPlasmaLayout(locale)
            })
        }
    }

    // Keep request identity across drawer lifetimes. A late history reply
    // must not populate a newly opened drawer, or re-create a closed one.
    Settings {
        id: clipboardSettings
        category: "Clipboard"
        property int expiryMinutes: 0
    }

    function applyClipboardExpiry() {
        const minutes = clipboardSettings.expiryMinutes
        nativePanel.configureClipboardExpiry(!sessionLocked && [1, 5, 15, 60].includes(minutes) ? minutes : 0)
    }

    function showClipboard() {
        if (privateTyping || !clipboardAvailable || sessionLocked)
            return
        if (clipboardPicker.showing) {
            clipboardPicker.close()
            return
        }
        let pins = []
        try {
            const data = JSON.parse(clipboardSettings.value("pins", "[]"))
            if (Array.isArray(data))
                pins = data.filter(entry => typeof entry === "string")
        } catch (error) {
            // Ignore an invalid local setting.
        }
        clipboardPicker.request = (clipboardPicker.request + 1) % 2147483647
        if (nativePanel.readClipboard(clipboardPicker.request, pins)) {
            const drawer = clipboardPicker.obtain()
            if (drawer)
                drawer.open()
            else
                nativePanel.closeClipboard(clipboardPicker.request)
        }
    }

    PopupSlot {
        id: clipboardPicker
        objectName: "clipboard-loader"
        property int request: 0
        file: "ClipboardPicker.qml"
        initialProperties: () => ({
            parent: Qt.binding(() => panel.popupParent),
            nativePanel: panel.nativeBridge,
            request: Qt.binding(() => clipboardPicker.request),
            expiryMinutes: Qt.binding(() => clipboardSettings.expiryMinutes),
            layoutKeys: Qt.binding(() => extras.layoutKeys),
            keyLayout: Qt.binding(() => keyboard.keyboard.keyboardLayoutLoader.item),
            localeName: Qt.binding(() => panel.suggestionLocale)
        })
        onLoaded: {
            item.aboutToShow.connect(() => clipboardPicker.animating = true)
            item.closed.connect(() => clipboardPicker.animating = false)
            item.openedChanged.connect(() => { if (item?.opened) panel.cancelDictation() })
            item.expirySelected.connect(minutes => {
                clipboardSettings.expiryMinutes = minutes
                clipboardSettings.sync()
                panel.applyClipboardExpiry()
            })
        }
    }

    OptionalSurface {
        id: gamepad
        objectName: "gamepad-loader"
        active: panel.gamepadActive
        file: "GamepadNavigation.qml"
        initialProperties: () => ({
            inputPanel: panel.inputPanel,
            clipboardPicker: Qt.binding(() => panel.clipboardMenu),
            languagePicker: Qt.binding(() => panel.languageSelector)
        })
        onLoaded: {
            item.dismissRequested.connect(() => panel.hideKeyboard())
            item.clipboardRequested.connect(() => {
                if (panel.clipboardAvailable)
                    panel.showClipboard()
            })
        }
    }

    Component.onCompleted: {
        panel.reloadAppearance()
        VirtualKeyboardSettings.styleName = "Breeze"
        editor.setAutoCapitalization(plasmaPreferences.autoCapitalizationEnabled)
        panel.updatePlasmaLocales()
        if (requestedLocale.length > 0)
            VirtualKeyboardSettings.locale = requestedLocale
        if (nativePanel.attach(panel, true)) {
            if (clipboardSettings.expiryMinutes) panel.applyClipboardExpiry()
            nativePanel.configurePad(padWithKeyboard)
            nativePanel.setKeyboardNavigation(keyboardNavigation, keyboardSelection)
            nativePanel.setTouchSuggestions(touchBar)
            panel.visible = true
            if (nativePanel.bindEditor(panel, editor)) {
                editor.forceActiveFocus()
                return
            }
        }
        Qt.callLater(() => Qt.exit(1))
    }
}
