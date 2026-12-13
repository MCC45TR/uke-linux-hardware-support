// SPDX-License-Identifier: MIT
import QtQuick
import org.kde.kwin as WM
import org.uke.stageeffect 1.0

Item {
    id: root
    property bool running: true
    property bool applying: false
    property var clients: []
    property bool single: false
    property bool recent: true
    property int previewScale: 100
    property int maxGroups: 6
    property int transitionMs: 285
    property bool desktopClick: true
    property bool center: true
    property bool flat: true
    property bool groupButton: true
    property bool touchEdge: true
    property var pending: null
    property int command: 0
    readonly property int select: 1
    readonly property int join: 2
    readonly property int detach: 3
    readonly property int desktop: 4
    readonly property int next: 5
    readonly property int joinAndTile: 6

    StageModel {
        id: engine
        onSettingsChanged: root.configure()
    }
    function configure() {
        single = engine.setting("Single", false)
        recent = engine.setting("Recent", true)
        previewScale = Math.round(engine.number("PreviewScale", 100, 70, 160) / 10) * 10
        maxGroups = engine.number("MaxGroups", 6, 2, 8)
        transitionMs = engine.number("TransitionMs", 285, 100, 500)
        center = engine.setting("Center", true)
        flat = engine.setting("Flat", true)
        groupButton = engine.setting("GroupButton", true)
        touchEdge = engine.setting("TouchEdge", true)
        desktopClick = engine.setting("Desktop", true)
        schedule()
    }
    function normal(w) {
        return w && !w.deleted && w.normalWindow && !w.transient &&
            !w.skipTaskbar && !w.skipSwitcher && w.minimizable &&
            !w.keepAbove && !w.onAllDesktops && w.desktops.length === 1 &&
            !w.specialWindow
    }
    function current(w, screen, desk) {
        return w.output === screen && w.desktops.includes(desk) &&
            (!w.activities.length || w.activities.includes(WM.Workspace.currentActivity))
    }
    function owner(w) {
        for (let i = 0; i < 16 && w && w.transientFor; ++i)
            w = w.transientFor
        return w
    }
    function schedule() {
        if (running && !applying) Qt.callLater(root.refresh)
    }
    function request(action, w) {
        if (!running || applying) return
        command = action
        pending = w
        schedule()
    }
    function track() {
        const list = []
        for (const w of WM.Workspace.windows)
            if (w && w.normalWindow && !w.deleted && !w.skipSwitcher) list.push(w)
        clients = list
        schedule()
    }
    function refresh() {
        if (!running || applying) return
        applying = true
        try {
            const action = command
            const target = pending
            command = 0
            pending = null
            const stack = WM.Workspace.stackingOrder
            const windows = []
            for (let i = stack.length - 1; i >= 0; --i) {
                const w = stack[i]
                if (!normal(w)) {
                    if (w && engine.owned(w)) engine.park(w, false)
                    continue
                }
                if (!w.minimized || engine.owned(w)) windows.push(w)
            }
            for (let i = 0; i < strips.count; ++i) {
                const strip = strips.objectAt(i)
                if (!strip || !strip.output) continue
                const screen = strip.output
                const desk = WM.Workspace.currentDesktopForScreen(screen)
                if (!desk) continue
                strip.area = WM.Workspace.clientArea(WM.Workspace.MaximizeArea, screen, desk)
                const local = windows.filter(w => current(w, screen, desk))
                const op = (target ? target.output : WM.Workspace.activeScreen) === screen ? action : 0
                const scope = JSON.stringify([screen.name, desk.id, WM.Workspace.currentActivity])
                const groups = engine.plan(scope, local, single, op === joinAndTile ? join : op, target)
                const front = groups[0]
                const cards = groups.slice(1)
                const before = strip.groups
                const oldStart = strip.start
                strip.groups = cards
                if (op) strip.offset = 0
                // Restore the new group before minimizing the old one. This avoids
                // KWin assigning focus to an unrelated client during the switch.
                for (let j = front.length - 1; j >= 0; --j) {
                    const w = front[j]
                    strip.setDestination(before, w, oldStart)
                    engine.park(w, false)
                    if (center && front.length === 1 && engine.firstPlacement(w))
                        strip.centerWindow(w)
                }
                for (const group of cards) {
                    for (const w of group) {
                        strip.setDestination(cards, w)
                        engine.park(w, true)
                    }
                }
                strip.ukeStageFlight = false
                if (op === joinAndTile && front.includes(target) && front.length > 1)
                    strip.arrange(front)
                strip.foreground = front
                if (op && front.length && (op !== select || owner(WM.Workspace.activeWindow) !== front[0]))
                    WM.Workspace.activeWindow = front[0]
            }
        } finally {
            applying = false
        }
    }
    function toggle() {
        running = !running
        pending = null
        command = 0
        if (running) request(select, owner(WM.Workspace.activeWindow))
        else engine.restore()
    }
    WM.ScreenEdgeHandler {
        id: touchEdgeHandler
        edge: WM.ScreenEdgeHandler.LeftEdge
        mode: WM.ScreenEdgeHandler.Touch
        enabled: {
            if (!root.running || !root.touchEdge) return false
            for (let i = 0; i < strips.count; ++i) {
                const strip = strips.objectAt(i)
                if (strip && strip.available && !strip.fullscreen && !strip.wanted) return true
            }
            return false
        }
        onActivated: {
            for (let i = 0; i < strips.count; ++i) {
                const strip = strips.objectAt(i)
                if (strip && strip.output === WM.Workspace.activeScreen && strip.available && !strip.fullscreen)
                    Qt.callLater(strip.revealByTouch)
            }
        }
    }
    Instantiator {
        id: strips
        model: WM.Workspace.screens
        delegate: Strip {
            required property var modelData
            output: modelData
            controller: root
            stateModel: engine
        }
        onObjectAdded: root.schedule()
    }
    Instantiator {
        model: root.clients
        delegate: Connections {
            required property var modelData
            property bool wasMoving: false
            property rect original
            property var startOutput
            target: modelData
            function onMinimizedChanged() {
                if (!modelData || root.applying) return
                if (!modelData.minimized && engine.owned(modelData))
                    root.request(root.select, modelData)
                else root.schedule()
            }
            function onInteractiveMoveResizeStarted() {
                wasMoving = root.running && modelData.move
                if (!wasMoving) return
                startOutput = modelData.output
                original = Qt.rect(modelData.x, modelData.y, modelData.width, modelData.height)
            }
            function onInteractiveMoveResizeFinished() {
                if (wasMoving && root.running && root.normal(modelData) && startOutput &&
                    startOutput === modelData.output && !modelData.tile && !modelData.maximizeMode) {
                    const g = startOutput.geometry
                    const p = WM.Workspace.cursorPos
                    if (p.x >= g.x && p.x < g.x + Math.min(156, g.width * 0.075 * root.previewScale / 100) &&
                        p.y >= g.y && p.y < g.y + g.height &&
                        (modelData.x !== original.x || modelData.y !== original.y)) {
                        modelData.frameGeometry = original
                        root.request(root.detach, modelData)
                    }
                }
                wasMoving = false
                startOutput = null
            }
            function onOutputChanged() { root.schedule() }
            function onDesktopsChanged() { root.schedule() }
            function onActivitiesChanged() { root.schedule() }
            function onKeepAboveChanged() { root.schedule() }
            function onSkipTaskbarChanged() { root.schedule() }
            function onSkipSwitcherChanged() { root.schedule() }
            function onFullScreenChanged() { root.schedule() }
        }
    }
    Connections {
        target: WM.Workspace
        function onWindowAdded(w) { if (w.normalWindow && !w.skipSwitcher) Qt.callLater(root.track) }
        function onWindowRemoved(w) { if (root.clients.includes(w)) Qt.callLater(root.track) }
        function onWindowActivated(w) {
            if (root.applying || !root.running || !w) return
            const parent = root.owner(w)
            if (root.normal(parent)) root.request(root.select, parent)
            else if (w.desktopWindow && root.desktopClick) root.request(root.desktop, w)
        }
        function onCurrentDesktopChanged() { root.request(root.select, root.owner(WM.Workspace.activeWindow)) }
        function onCurrentActivityChanged() { root.request(root.select, root.owner(WM.Workspace.activeWindow)) }
        function onScreensChanged() { root.schedule() }
        function onVirtualScreenGeometryChanged() { root.schedule() }
    }
    WM.ShortcutHandler {
        name: "UkeStageToggle"
        text: "Uke Stage — Toggle"
        sequence: ""
        onActivated: root.toggle()
    }
    WM.ShortcutHandler {
        name: "UkeStageNext"
        text: "Uke Stage — Previous group"
        sequence: ""
        onActivated: root.request(root.next, null)
    }
    WM.ShortcutHandler {
        name: "UkeStageDetach"
        text: "Uke Stage — Move window to the strip"
        sequence: ""
        onActivated: root.request(root.detach, root.owner(WM.Workspace.activeWindow))
    }
    Component.onCompleted: {
        engine.retireLegacyKeys()
        configure()
        track()
        request(select, owner(WM.Workspace.activeWindow))
    }
    Component.onDestruction: {
        running = false
        engine.restore()
    }
}
