pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.VirtualKeyboard

Item {
    id: extras

    required property var keyboard
    required property var nativePanel
    required property bool normalMode
    required property bool showArrows
    required property bool showTab
    required property bool showModifiers
    property bool terminalEditor: false
    required property bool showHints
    required property bool blurred
    required property real keyOpacity
    property bool privateTyping: false
    required property bool clipboardAvailable
    required property bool split
    required property bool emojiKey
    required property bool holdEnabled
    required property int holdDelay
    signal clipboardRequested()
    signal emojiRequested(Item anchor)
    signal languageRequested(Item anchor)
    readonly property var symbols: ({
        q:"@", w:"\\", e:"|", r:"=", t:"[", y:"]", u:"<", "ı":">", o:"{", p:"}", "ğ":"°", "ü":"€",
        a:"%", s:"#", d:"₺", f:"_", g:"&", h:"-", j:"+", k:"(", l:")", "ş":"/", i:"~",
        z:"*", x:"\"", c:"'", v:":", b:";", n:"!", m:"?", "ö":"\\", "ç":"%", ",":";", ".":"!",
        "1":"!", "2":"'", "3":"^", "4":"+", "5":"%", "6":"&", "7":"/", "8":"(", "9":")",
        "0":"=", "*":"?", "-":"_", "/":"\\", ":":";", "@":"#", "'":"\"", "!":"?", "?":"!"
    })
    readonly property var accents: ({
        a:"âäáàåã", c:"çćč", e:"éèêë", g:"ğġ", i:"ıîíìï", "ı":"iî", n:"ñń", o:"öôóòø",
        s:"şßśš", u:"üûúù", y:"ýÿ", z:"žź", "ç":"cć", "ğ":"g", "ö":"oø", "ş":"s", "ü":"u"
    })
    readonly property var punctuation: Array.from("&%+\"-:'@;/()#!,?")
    readonly property var shiftKey: layoutKeys.find(key => key?.key === Qt.Key_Shift)
    readonly property var backspace: layoutKeys.find(key => key?.key === Qt.Key_Backspace)
    property var splitKeys: []
    property var clipboardRow: null
    property Item previewCap
    property var holdKey: null
    property int holdId: -1
    property point holdPosition
    property bool selecting: false
    readonly property bool choosing: choices.visible
    readonly property bool accessorySlot: normalMode && !!clipboardRow && !!backspace
    readonly property bool reserveClipboard: accessorySlot && clipboardAvailable && !privateTyping
    readonly property bool reservePrivate: accessorySlot && privateTyping
    property bool control: false
    property bool alt: false
    property var layoutKeys: []
    // Some locales use a second Loader for switching symbol pages.
    readonly property var outerLayout: keyboard.keyboardLayoutLoader.item
    readonly property var currentLayout: outerLayout?.item ?? outerLayout
    property bool numberStrip: false
    readonly property var digitRow: {
        if (!numberStrip || !keyboard.symbolMode || !currentLayout)
            return null
        const row = currentLayout.children[0]
        if (!row || row.children.length !== 10)
            return null
        const digits = Array.from(row.children, key => key.text).sort().join("")
        return digits === "0123456789" ? row : null
    }
    Binding {
        target: extras.digitRow
        property: "visible"
        when: !!extras.digitRow
        value: false
        restoreMode: Binding.RestoreBindingOrValue
    }
    readonly property Item area: keyboard.keyboardInputArea
    readonly property var spaceKey: layoutKeys.find(key => key?.keyType === QtVirtualKeyboard.KeyType.SpaceKey)
    readonly property var languageKey: layoutKeys.find(key => key?.keyType === QtVirtualKeyboard.KeyType.ChangeLanguageKey && key.visible)
    property Component labelStyle: keyboard.style.keyPanel
    property bool offerPin: false
    signal pinRequested()
    readonly property bool spaceAccessories: normalMode && !!spaceKey && showArrows
    readonly property bool reserveTab: normalMode && (showTab || terminalEditor) && !!clipboardRow && !!shiftKey
    // The outer row owns one slot per letter, including wrapped edge keys.
    // Use its full allocation before margins so resizing cannot feed back.
    readonly property int splitGap: split ? Math.round(area.width * 0.32) : 0
    readonly property int accessoryWidth: {
        if (!clipboardRow || !(reserveTab || reserveClipboard || reservePrivate))
            return 0
        const slots = rowKeys(clipboardRow).length + Number(reserveTab) + Number(reserveClipboard || reservePrivate)
        return Math.max(1, Math.round((clipboardRow.parent.width - splitGap) / slots))
    }
    readonly property var modifierAnchor: languageKey || spaceKey
    readonly property bool reserveModifiers: normalMode && (showModifiers || terminalEditor) && !!modifierAnchor
    readonly property int bottomUnit: Math.max(1, Math.round(area.width / (showModifiers && showArrows ? 15 : 12)))

    function rowKeys(row) {
        // Turkish F generates letters with a zero-width Repeater in the row.
        return Array.from(row.children).filter(item => !(item instanceof Repeater))
    }

    function collectKeys() {
        const layout = currentLayout
        const keys = []
        const pending = layout ? [layout] : []
        while (pending.length > 0) {
            const item = pending.pop()
            if (typeof item.keyType === "number" && typeof item.smallText === "string")
                keys.push(item)
            else
                pending.push(...item.children)
        }
        // Qt layouts can indent a row with an empty edge key inside
        // a fixed-width wrapper. Give that space to its printable neighbour.
        for (const key of keys) {
            if (key.keyType !== QtVirtualKeyboard.KeyType.FillerKey)
                continue
            const siblings = key.parent.children
            if (siblings[0] !== key && siblings[siblings.length - 1] !== key)
                continue
            key.visible = false
            if (siblings.length === 2) {
                const neighbour = siblings[siblings[0] === key ? 1 : 0]
                if (neighbour.text && !neighbour.functionKey) {
                    neighbour.Layout.fillWidth = true
                    // A wrapped letter now occupies one slot, like its peers.
                    if (key.parent !== layout && key.parent.parent?.keyWeight > 0) {
                        key.parent.Layout.fillWidth = true
                        key.parent.Layout.preferredWidth = key.parent.parent.keyWeight
                    }
                }
            }
        }
        const layoutRows = layout ? Array.from(layout.children).filter(row => row.children.length > 2) : []
        const erase = keys.find(key => key.key === Qt.Key_Backspace)
        const index = erase ? layoutRows.indexOf(erase.parent) : -1
        clipboardRow = index > 0 ? layoutRows[index - 1] : null
        splitKeys = layoutRows.slice(0, index + 1).map(row => {
            const cells = rowKeys(row)
            return cells[Math.ceil(cells.length / 2) - 1]
        })
        layoutKeys = keys
    }

    function keyPosition(key, relativeTo, root) {
        if (!key)
            return Qt.point(0, 0)
        let x = 0
        let y = 0
        for (let item = key; item && item !== root; item = item.parent) {
            x += item.x
            y += item.y
        }
        for (let item = relativeTo; item && item !== root; item = item.parent) {
            x -= item.x
            y -= item.y
        }
        return Qt.point(x, y)
    }

    // Some Qt input modes treat every Shift tap as a caps toggle. Count
    // consecutive taps ourselves and leave the Qt state available to IMEs.
    Timer { id: secondTap; interval: Qt.styleHints.mouseDoubleClickInterval }

    function shiftTap(wasLocked) {
        const handler = InputContext.priv.shiftHandler
        handler.clearToggleShiftTimer()
        const lock = secondTap.running && !wasLocked
        secondTap.stop()
        handler.capsLockActive = lock
        handler.shiftActive = !wasLocked
        if (!wasLocked && !lock)
            secondTap.start()
    }

    function consumeShift() {
        secondTap.stop()
        const handler = InputContext.priv.shiftHandler
        if (!handler.capsLockActive) {
            handler.clearToggleShiftTimer()
            handler.shiftActive = false
        }
    }

    function alternatives(text, stock) {
        const symbol = symbols[text.toLowerCase()]
        const list = symbol ? [symbol] : []
        const variants = accents[text.toLowerCase()] || ""
        for (const entry of [...(stock || []), ...Array.from(variants)]) {
            if (entry && entry !== text && !list.includes(entry))
                list.push(entry)
        }
        if (text === "," || text === "." || list.length < 2) {
            for (const entry of punctuation) {
                if (!list.includes(entry))
                    list.push(entry)
            }
        }
        return list.slice(0, 16)
    }

    function showChoices(key, text) {
        selecting = false
        const list = alternatives(text, key.effectiveAlternativeKeys)
        if (list.length)
            choices.present(key, list, previewCap)
    }

    function dragChoice(item, x, y) {
        if (!choosing)
            return
        // On compact layouts the expanded grid can cover the held key.
        // Ignore finger jitter until the user starts dragging, then track
        // every cell, including a return to the original contact position.
        if (!selecting) {
            const dx = x - holdPosition.x
            const dy = y - holdPosition.y
            const threshold = Math.min(choices.cell / 4, Math.max(4, Qt.styleHints.startDragDistance))
            if (dx * dx + dy * dy < threshold * threshold)
                return
            selecting = true
        }
        choices.track(item, x, y)
    }

    function commitChoice() {
        const text = choices.selected
        choices.choices = []
        if (text) {
            activateKey(0, text)
            consumeShift()
        } else
            nativePanel.cancelKey()
        cancelHold()
    }

    function finishOrphanedTap(key) {
        if (visible && key && keyboard.activeKey === key && !keyboard.activeTouchPoint
                && !choosing && !keyboard.navigationModeActive) {
            cancelHold()
            area.releaseActiveKey()
        }
    }

    function cancelHold() {
        hold.stop()
        holdId = -1
        holdPosition = Qt.point(0, 0)
        selecting = false
        holdKey = null
        if (choices.choices.length) {
            choices.choices = []
            nativePanel.cancelKey()
        }
    }

    CharacterChoices {
        id: choices
        style: extras.keyboard.style
        parent: extras.parent
    }

    Timer {
        id: hold
        interval: Math.max(1, extras.holdDelay)
        onTriggered: {
            const key = extras.holdKey
            if (!key || extras.keyboard.activeKey !== key || !extras.normalMode)
                return
            // Capture the visible preview before Qt clears its active key.
            extras.showChoices(key, key.text)
            InputContext.inputEngine.virtualKeyCancel()
            extras.area.reset()
        }
    }

    Connections {
        target: extras.area
        function onPressed(points) {
            if (extras.holdId !== -1 || points.length !== 1) {
                extras.cancelHold()
                return
            }
            if (!extras.normalMode || !extras.holdEnabled)
                return
            const p = points[0]
            const key = extras.area.keyOnPoint(p.x, p.y)
            if (!key || key.functionKey || !key.text || key.text.trim().length === 0)
                return
            extras.holdPosition = Qt.point(p.x, p.y)
            extras.holdKey = key
            extras.holdId = p.pointId
            extras.nativePanel.beginKey()
            hold.restart()
        }
        function onUpdated(points) {
            const p = points.find(point => point.pointId === extras.holdId)
            if (!p)
                return
            if (extras.choosing)
                extras.dragChoice(extras.area, p.x, p.y)
            else if (extras.area.keyOnPoint(p.x, p.y) !== extras.holdKey)
                extras.cancelHold()
            else
                extras.holdPosition = Qt.point(p.x, p.y)
        }
        function onReleased(points) {
            // Qt commits the earlier thumb on the second press. Some touch
            // backends then drop the remaining TouchPoint when the first
            // finger lifts, without delivering a second release.
            const active = extras.keyboard.activeTouchPoint
            const key = extras.keyboard.activeKey
            if (active && key && !key.functionKey && !points.some(p => p.pointId === active.pointId))
                Qt.callLater(extras.finishOrphanedTap, key)
            if (!points.some(point => point.pointId === extras.holdId))
                return
            if (extras.choosing)
                extras.commitChoice()
            else
                extras.cancelHold()
        }
        function onCanceled() { extras.cancelHold() }
    }

    function clearModifiers() {
        if (!control && !alt)
            return
        control = false
        alt = false
        nativePanel.cancelShortcut()
    }

    function toggleModifier(isControl) {
        if (!control && !alt && !nativePanel.beginShortcut())
            return
        if (isControl)
            control = !control
        else
            alt = !alt
        if (!control && !alt)
            nativePanel.cancelShortcut()
    }

    function activateKey(code, text) {
        if (control || alt) {
            nativePanel.sendShortcut(code, text, control, alt)
            nativePanel.cancelKey()
            clearModifiers()
        } else if (text.length > 0) {
            nativePanel.typeText(text)
        } else {
            nativePanel.navigateEditor(code, 1)
            nativePanel.cancelKey()
        }
    }

    function stylePanel(key) {
        const loader = key && key.children.find(child => child.item && child.item.control === key)
        return loader ? loader.item : null
    }

    onNormalModeChanged: if (!normalMode) { clearModifiers(); cancelHold() }
    onHoldEnabledChanged: if (!holdEnabled) cancelHold()
    onTerminalEditorChanged: clearModifiers()
    onShowModifiersChanged: if (!showModifiers) clearModifiers()
    Component.onCompleted: collectKeys()

    onCurrentLayoutChanged: {
        clearModifiers()
        cancelHold()
        // Reserve the accessory slots before Qt lays out the first frame,
        // including the inner Loader used by the symbol pages.
        collectKeys()
    }

    Repeater {
        // Let bindings restore the original keys before removing their
        // delegates. A quick hardware reconnect can reuse the same layout.
        readonly property bool needed: extras.blurred || extras.normalMode
        property bool retained: false
        function retire() { retained = needed }
        onNeededChanged: {
            if (needed)
                retained = true
            else
                Qt.callLater(retire)
        }
        Component.onCompleted: retained = needed
        model: retained ? extras.layoutKeys : []
        delegate: Item {
            id: decoration
            required property var modelData
            readonly property var key: modelData
            readonly property var style: extras.stylePanel(key)
            readonly property var surface: style && style.background && style.background.shadow ? style.background : null
            readonly property var alternatives: key?.effectiveAlternativeKeys
            property string stockHint
            readonly property string symbol: extras.symbols[key?.text?.toLowerCase()] || ""
            readonly property bool printable: !!key && !key.functionKey && !!key.text && key.text.trim().length > 0
            readonly property bool splitAfter: !!key && extras.split && extras.splitKeys.includes(key)
            Binding {
                target: decoration.key?.Layout ?? null
                property: "rightMargin"
                value: extras.splitGap
                when: decoration.splitAfter
            }
            Binding {
                target: decoration.key
                property: "weight"
                value: extras.bottomUnit
                when: (extras.spaceAccessories || extras.reserveModifiers) && decoration.key !== extras.spaceKey
                    && !!extras.spaceKey && !!decoration.key && decoration.key.parent === extras.spaceKey.parent
            }
            property var stockAlternatives: []
            property bool captured: false
            Component.onCompleted: {
                if (!key) return
                stockHint = key.smallText
                stockAlternatives = Array.from(key.alternativeKeys || [])
                captured = true
            }

            Binding {
                target: decoration.surface
                property: "color"
                value: decoration.surface ? Qt.alpha(decoration.style.color, extras.keyOpacity) : "transparent"
                when: extras.blurred && !!decoration.surface
                restoreMode: Binding.RestoreBindingOrValue
            }
            Binding {
                target: decoration.surface?.shadow ?? null
                property: "size"
                value: 0
                when: extras.blurred && !!decoration.surface
                restoreMode: Binding.RestoreBindingOrValue
            }
            Binding {
                target: decoration.surface?.shadow ?? null
                property: "color"
                value: "transparent"
                when: extras.blurred && !!decoration.surface
                restoreMode: Binding.RestoreBindingOrValue
            }
            Binding {
                target: decoration.key
                property: "alternativeKeys"
                value: extras.alternatives(decoration.key?.text ?? "", decoration.stockAlternatives)
                when: decoration.captured && extras.normalMode && extras.holdEnabled && decoration.printable
                restoreMode: Binding.RestoreBindingOrValue
            }
            Binding {
                target: decoration.key
                property: "smallText"
                value: decoration.symbol || decoration.alternatives?.[0] || ""
                when: decoration.captured && extras.normalMode && extras.showHints
                    && decoration.printable && !!decoration.alternatives?.length
                restoreMode: Binding.RestoreBindingOrValue
            }
            Binding {
                target: decoration.key
                property: "smallTextVisible"
                value: extras.showHints
                when: decoration.captured && extras.normalMode && decoration.printable && !!decoration.alternatives?.length
                restoreMode: Binding.RestoreBindingOrValue
            }
        }
    }

    // Qt's Shift key may emit clicked on both edges. A single contact must
    // produce exactly one tap, even when the compositor synthesizes a mouse.
    MultiPointTouchArea {
        id: shiftTarget
        objectName: "single-shift"
        parent: extras.area.parent
        readonly property point origin: extras.keyPosition(extras.shiftKey, parent, extras.keyboard)
        x: origin.x
        y: origin.y
        width: extras.shiftKey?.width ?? 0
        height: extras.shiftKey?.height ?? 0
        z: 2
        visible: !!extras.shiftKey && extras.shiftKey.visible && !extras.keyboard.symbolMode
        maximumTouchPoints: 1
        minimumTouchPoints: 1
        mouseEnabled: true
        property var candidate: null
        property bool swiping: false
        property bool startedLocked: false
        property bool canDrag: false
        function updateCandidate(p) {
            if (!canDrag || !extras.normalMode)
                return
            if (!swiping && contains(Qt.point(p.x, p.y)))
                return
            swiping = true
            capsHold.stop()
            secondTap.stop()
            const pos = mapToItem(extras.area, p.x, p.y)
            const key = extras.area.keyOnPoint(pos.x, pos.y)
            candidate = key && !key.functionKey && key.enabled && key.visible && key.text
                && key.text.toUpperCase() !== key.text.toLowerCase() ? key : null
        }
        function finish(commit) {
            capsHold.stop()
            if (canDrag) {
                let text = ""
                if (swiping) {
                    if (commit && candidate && extras.normalMode)
                        text = candidate.text.toLocaleUpperCase(Qt.locale(InputContext.locale))
                    const handler = InputContext.priv.shiftHandler
                    handler.clearToggleShiftTimer()
                    handler.capsLockActive = startedLocked
                    handler.shiftActive = startedLocked
                }
                extras.nativePanel.finishShiftDrag(text)
            }
            candidate = null
            canDrag = false
            swiping = false
        }
        onGestureStarted: gesture => gesture.grab()
        onPressed: {
            startedLocked = InputContext.capsLockActive
            canDrag = extras.normalMode && !extras.control && !extras.alt && extras.nativePanel.beginShiftDrag()
            extras.shiftTap(startedLocked)
            capsHold.restart()
        }
        onUpdated: points => updateCandidate(points[0])
        onReleased: points => {
            updateCandidate(points[0])
            finish(true)
        }
        onCanceled: finish(false)
        onVisibleChanged: if (!visible && canDrag) finish(false)
        Rectangle {
            parent: shiftTarget.parent
            readonly property var key: shiftTarget.candidate
            readonly property point origin: extras.keyPosition(key, parent, extras.keyboard)
            x: origin.x + 2
            y: origin.y + 2
            width: Math.max(0, (key?.width ?? 0) - 4)
            height: Math.max(0, (key?.height ?? 0) - 4)
            radius: Math.max(2, height * 0.055)
            z: 4
            visible: !!key
            color: Qt.alpha(palette.highlight, 0.22)
            border.color: palette.highlight
            border.width: 1
        }
        Timer {
            id: capsHold
            interval: Math.max(300, extras.holdDelay)
            onTriggered: {
                secondTap.stop()
                InputContext.priv.shiftHandler.capsLockActive = true
            }
        }
    }

    Binding {
        target: extras.clipboardRow?.Layout ?? null
        property: "rightMargin"
        value: extras.offerPin ? (extras.backspace?.width ?? 0) : extras.accessoryWidth
        when: extras.reserveClipboard || extras.reservePrivate || (extras.offerPin && !!extras.clipboardRow)
    }
    Binding {
        target: extras.clipboardRow?.Layout ?? null
        property: "leftMargin"
        value: extras.accessoryWidth
        when: extras.reserveTab
    }

    NormalKey {
        objectName: "normal-navigation-" + Qt.Key_Tab
        parent: extras.area.parent
        readonly property point origin: extras.keyPosition(extras.clipboardRow, parent, extras.keyboard)
        x: origin.x - width
        y: origin.y
        width: extras.accessoryWidth
        height: extras.clipboardRow?.height ?? 0
        z: 2
        visible: extras.reserveTab
        text: qsTr("Tab")
        Accessible.name: text
        symbol: "icons/tab.svg"
        surfaceOpacity: extras.blurred ? extras.keyOpacity : 1
        onPressed: extras.nativePanel.beginKey()
        onClicked: extras.activateKey(Qt.Key_Tab, "")
        onCanceled: extras.nativePanel.cancelKey()
    }

    PanelKey {
        objectName: "lock-show-pin"
        parent: extras.area.parent
        readonly property point origin: extras.keyPosition(extras.backspace, parent, extras.keyboard)
        x: origin.x
        y: origin.y - height
        width: extras.backspace?.width ?? 0
        height: extras.clipboardRow?.height ?? 0
        z: 2
        visible: extras.offerPin && !!extras.clipboardRow && !!extras.backspace
        panelDelegate: extras.labelStyle
        text: "PIN"
        Accessible.name: qsTr("Show as PIN pad")
        onClicked: extras.pinRequested()
    }

    Binding {
        target: extras.modifierAnchor?.Layout ?? null
        property: "leftMargin"
        value: (extras.showModifiers ? 2 : 1) * extras.bottomUnit
        when: extras.reserveModifiers
    }
    Row {
        id: modifiersRow
        parent: extras.area.parent
        readonly property point origin: extras.keyPosition(extras.modifierAnchor, parent, extras.keyboard)
        x: origin.x - width
        y: origin.y
        height: extras.modifierAnchor?.height ?? 0
        z: 2
        visible: extras.reserveModifiers
        ModifierKey { objectName: "normal-control-key"; text: "Ctrl"; controlKey: true; checked: extras.control }
        ModifierKey { objectName: "normal-alt-key"; visible: extras.showModifiers; text: "Alt"; controlKey: false; checked: extras.alt }
    }

    // A status icon only. Keep the row geometry stable when a field changes
    // privacy hints without introducing a button, a grab or a tooltip window.
    Item {
        objectName: "private-typing-indicator"
        parent: clipboardKey.parent
        x: clipboardKey.x
        y: clipboardKey.y
        width: clipboardKey.width
        height: clipboardKey.height
        z: 2
        visible: extras.reservePrivate
        Accessible.role: Accessible.Graphic
        Accessible.name: qsTr("Private typing · Suggestions, clipboard and dictation are off")
        KeyboardIcon {
            anchors.centerIn: parent
            width: Math.min(22, parent.width * 0.6, parent.height * 0.5)
            height: width
            fallback: "icons/private-typing.svg"
            color: clipboardKey.palette.buttonText
        }
    }

    NormalKey {
        id: clipboardKey
        objectName: "open-keyboard-clipboard"
        parent: extras.area.parent
        readonly property point origin: extras.keyPosition(extras.clipboardRow, parent, extras.keyboard)
        x: origin.x + (extras.clipboardRow?.width ?? 0)
        y: origin.y
        width: extras.accessoryWidth
        height: extras.clipboardRow?.height ?? 0
        z: 2
        visible: extras.reserveClipboard
        symbol: "icons/clipboard.svg"
        Accessible.name: qsTr("Clipboard")
        surfaceOpacity: extras.blurred ? extras.keyOpacity : 1
        onClicked: extras.clipboardRequested()
        onPressAndHold: extras.clipboardRequested()
    }

    Binding {
        target: extras.stylePanel(extras.languageKey)
        property: "visible"
        value: false
        when: extras.normalMode && extras.emojiKey && !!target
    }
    NormalKey {
        id: emoji
        objectName: "emoji-key"
        parent: extras.area.parent
        readonly property point origin: extras.keyPosition(extras.languageKey, parent, extras.keyboard)
        x: origin.x
        y: origin.y
        width: extras.languageKey?.width ?? 0
        height: extras.languageKey?.height ?? 0
        visible: extras.normalMode && extras.emojiKey && !!extras.languageKey
        z: 2
        symbol: "icons/emoji.svg"
        Accessible.name: qsTr("Emoji")
        surfaceOpacity: extras.blurred ? extras.keyOpacity : 1
        onClicked: extras.emojiRequested(emoji)
        onPressAndHold: extras.languageRequested(emoji)
    }

    Binding {
        target: extras.stylePanel(extras.spaceKey)
        property: "visible"
        value: false
        when: extras.spaceAccessories && !!target
        restoreMode: Binding.RestoreBindingOrValue
    }

    RowLayout {
        id: spaceRow
        objectName: "normal-space-row"
        parent: extras.area.parent
        readonly property point origin: extras.keyPosition(extras.spaceKey, parent, extras.keyboard)
        readonly property real unit: Math.min(height, width / 6)
        x: origin.x
        y: origin.y
        z: 2
        width: extras.spaceKey?.width ?? 0
        height: extras.spaceKey?.height ?? 0
        visible: extras.spaceAccessories
        spacing: 0

        Rectangle {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.margins: Math.max(1, Math.round(spaceRow.height * 0.045))
            radius: Math.max(2, Math.round(height * 0.045))
            color: Qt.alpha(extras.spaceKey?.pressed ? palette.highlight : Qt.lighter(palette.window, 1.12),
                            extras.blurred ? extras.keyOpacity : 1)
            Text {
                anchors.centerIn: parent
                width: Math.max(0, parent.width - 4)
                text: Qt.locale(InputContext.locale).nativeLanguageName
                color: extras.spaceKey?.pressed ? palette.highlightedText : palette.buttonText
                horizontalAlignment: Text.AlignHCenter
                font.pixelSize: Math.max(8, Math.min(18, parent.height * 0.31))
                elide: Text.ElideRight
            }
        }

        NavigationKey { code: Qt.Key_Left; text: qsTr("Left arrow"); symbol: "icons/arrow-left.svg" }
        NavigationKey { code: Qt.Key_Up; text: qsTr("Up arrow"); symbol: "icons/arrow-up.svg" }
        NavigationKey { code: Qt.Key_Down; text: qsTr("Down arrow"); symbol: "icons/arrow-down.svg" }
        NavigationKey { code: Qt.Key_Right; text: qsTr("Right arrow"); symbol: "icons/arrow-right.svg" }
    }

    component ModifierKey: PanelKey {
        required property bool controlKey
        panelDelegate: extras.labelStyle
        width: extras.bottomUnit
        height: modifiersRow.height
        blurred: extras.blurred
        keyOpacity: extras.keyOpacity
        onClicked: extras.toggleModifier(controlKey)
    }

    component NavigationKey: NormalKey {
        required property int code
        objectName: "normal-navigation-" + code
        visible: extras.showArrows
        Layout.preferredWidth: spaceRow.unit
        Layout.fillHeight: true
        surfaceOpacity: extras.blurred ? extras.keyOpacity : 1
        autoRepeat: !extras.control && !extras.alt
        onPressed: extras.nativePanel.beginKey()
        onClicked: extras.activateKey(code, "")
        onCanceled: extras.nativePanel.cancelKey()
    }

    MultiPointTouchArea {
        id: shortcutTarget
        parent: extras.area.parent
        x: extras.area.x
        y: extras.area.y
        width: extras.area.width
        height: extras.area.height
        z: 1
        visible: extras.normalMode && (extras.control || extras.alt)
        mouseEnabled: true
        minimumTouchPoints: 1
        maximumTouchPoints: 1
        containmentMask: shortcutMask
        property var pressedKey: null

        function shortcutKey(x, y) {
            const key = extras.area.keyOnPoint(x, y)
            return key && key.visible && key.enabled && (!key.functionKey
                || [Qt.Key_Space, Qt.Key_Backspace, Qt.Key_Return, Qt.Key_Enter, Qt.Key_Tab].includes(key.key)) ? key : null
        }
        onPressed: points => pressedKey = shortcutKey(points[0].x, points[0].y)
        onReleased: points => {
            if (pressedKey && pressedKey === shortcutKey(points[0].x, points[0].y))
                extras.activateKey(pressedKey.key, pressedKey.text)
            pressedKey = null
        }
        onCanceled: pressedKey = null
    }

    QtObject {
        id: shortcutMask
        function contains(position: point): bool {
            return !!shortcutTarget.shortcutKey(position.x, position.y)
        }
    }
}
