// SPDX-License-Identifier: MIT
import QtQuick
import QtQml.Models
import org.kde.kwin as WM
import org.uke.stageactivation 1.0

Item {
    id: root
    property bool running: true
    property bool applying: false
    property bool starting: true
    property bool separateOnStart: true
    property var activationSettings: null
    property var clients: []
    property var attentionClients: []
    readonly property var attentionWindows: running && !locked ?
        attentionClients.filter(w => w && !w.deleted && !w.active && w.demandsAttention) : []
    readonly property var attentionOwners: attentionWindows.map(w => owner(w))
    property var popups: []
    property var panels: []
    property var pinnedWindows: []
    readonly property var springStages: new Map()
    property var springFocus: null
    property var fileReturn: null
    property var movingWindow: null
    property var comparison: null
    property var cycleOrder: []
    property point movePoint
    readonly property var detachedFrames: new Map()
    readonly property alias fileDrag: fileDrag
    readonly property bool locked: fileDrag.locked
    property string overviewScreen: ""
    property var overviewSections: []
    property string overviewApp: ""
    property string overviewTitle: ""
    property bool limitDesktops: true
    property bool limitActivities: true
    property bool openTextDrops: false
    property bool returnToDisplay: true
    property var pendingLaunch: null
    property var overviewTransfer: null
    property var pendingSource: null
    property int edge: 0
    property int edgeAlignment: 1
    property bool showAddButton: true
    property bool centerAddButton: false
    property bool showIcons: true
    property string display: "all"
    // KWin's output order tracks the primary display independently of focus.
    function includesScreen(screen) {
        if (display === "all") return true
        const primary = WM.Workspace.screenOrder[0] || WM.Workspace.screens[0]
        if (display === "primary") return screen === primary
        const selected = WM.Workspace.screens.find(output => output.name === display)
        return screen === (selected || primary)
    }
    property int spacing: 8
    property int cornerRadius: 0
    property int tilt: 32
    property bool single: false
    property bool recent: true
    property int previewScale: 100
    property int maxGroups: 6
    property int transitionMs: 285
    property bool followPlasmaMotion: true
    property bool keyboardNavigation: true
    readonly property int effectiveDuration: engine.animationFactor <= 0 ? 0 :
        Math.round(transitionMs * (followPlasmaMotion ? engine.animationFactor : 1))
    readonly property var previousStack: new Map()
    readonly property var scopes: new Map()
    readonly property var disconnected: new Map()
    property var outputNames: []
    property var migratingGroups: []
    property int motionCurve: Easing.InOutSine
    property bool desktopClick: true
    property bool center: true
    property bool flat: false
    property bool sharedTilt: true
    property bool groupButton: true
    property bool tileOnAdd: true
    property bool touchEdge: true
    property bool rememberOrder: true
    property var pending: null
    property int command: 0
    readonly property int select: 1
    readonly property int join: 2
    readonly property int detach: 3
    readonly property int desktop: 4
    readonly property int next: 5
    readonly property int joinAndTile: 6
    readonly property int dropWindow: 7
    readonly property int splitStage: 8

    StageFileDrag {
        id: fileDrag
        enabled: root.running && !locked
        watchEscape: root.running && !locked && (!!root.movingWindow || active ||
            root.comparison || root.anyStrip(strip => strip.dragging))
        onEscapePressed: Qt.callLater(root.escapeInteractions)
        onPositionChanged: Qt.callLater(root.offerDrop)
        onActiveChanged: if (active) {
            root.springFocus = root.owner(WM.Workspace.activeWindow)
            Qt.callLater(root.offerDrop)
        }
        onFinished: dropped => root.finishFileSpring(dropped)
        onPanelDropped: drop => root.acceptPanelDrop(drop)
        onLockedChanged: {
            if (locked) root.cancelInteractions()
            else root.schedule()
        }
    }
    StageTray {
        running: root.running
        onToggleRequested: root.toggle()
        onOverviewRequested: Qt.callLater(root.overviewFromTray)
    }
    StageModel {
        id: engine
        onSettingsChanged: root.configure()
    }
    function configure() {
        edge = engine.number("Edge", 0, 0, 3)
        edgeAlignment = engine.number("EdgeAlignment", 1, 0, 2)
        showAddButton = engine.setting("ShowAddButton", true)
        centerAddButton = engine.setting("CenterAddButton", false)
        showIcons = engine.setting("ShowIcons", true)
        display = engine.display()
        const desktops = engine.setting("LimitDesktops", true)
        const activities = engine.setting("LimitActivities", true)
        const scopeChanged = limitDesktops !== desktops || limitActivities !== activities
        closeComparison(false)
        limitDesktops = desktops
        limitActivities = activities
        openTextDrops = engine.setting("OpenTextDrops", false)
        returnToDisplay = engine.setting("ReturnToDisplay", true)
        separateOnStart = engine.setting("SeparateOnStart", true)
        single = engine.setting("Single", false)
        recent = engine.setting("Recent", true)
        previewScale = Math.round(engine.number("PreviewScale", 100, 70, 160) / 10) * 10
        maxGroups = engine.number("MaxGroups", 6, 2, 8)
        transitionMs = engine.number("TransitionMs", 285, 100, 500)
        followPlasmaMotion = engine.setting("FollowPlasmaMotion", true)
        keyboardNavigation = engine.setting("KeyboardNavigation", true)
        motionCurve = [Easing.InOutSine, Easing.InOutCubic, Easing.InOutQuad, Easing.OutCubic]
            [engine.number("MotionCurve", 0, 0, 3)]
        cornerRadius = Math.max(0, Math.min(6, engine.setting("CornerRadiusStep", 0))) * 2
        spacing = engine.number("Spacing", 8, 0, 64)
        tilt = engine.number("Tilt", 32, 5, 60)
        center = engine.setting("Center", true)
        flat = engine.setting("Flat", false)
        sharedTilt = engine.setting("SharedTilt", true)
        groupButton = engine.setting("GroupButton", true)
        tileOnAdd = engine.setting("TileOnAdd", true)
        touchEdge = engine.setting("TouchEdge", true)
        rememberOrder = engine.setting("RememberOrder", true)
        desktopClick = engine.setting("Desktop", true)
        if (scopeChanged) request(select, owner(WM.Workspace.activeWindow))
        else schedule()
    }
    function normal(w) {
        return w && w !== activationSettings && !w.deleted && w.normalWindow && !w.transient &&
            !w.skipTaskbar && !w.skipSwitcher && w.minimizable &&
            (!w.keepAbove || isPinned(w)) && !w.onAllDesktops && w.desktops.length === 1 &&
            !w.specialWindow
    }
    function isSettingsWindow(w) {
        if (!w) return false
        const names = ["systemsettings", "org.kde.systemsettings", "kdesystemsettings",
                       "org.kde.kdesystemsettings", "kcmshell6", "org.kde.kcmshell6"]
        return [w.desktopFileName, w.resourceClass].some(name =>
            name && names.includes(name.toLowerCase().replace(/\.desktop$/, "")))
    }
    function isPinned(w) { return pinnedWindows.includes(w) }
    function unpin(w) {
        pinnedWindows = pinnedWindows.filter(member => member !== w)
        if (w && !w.deleted && w.keepAbove) w.keepAbove = false
        schedule()
    }
    function togglePin(w) {
        if (!running || locked || !normal(w)) return
        closeComparison(false)
        if (isPinned(w)) return unpin(w)
        pinnedWindows = [...pinnedWindows, w]
        w.keepAbove = true
        if (!w.keepAbove) return unpin(w)
        restoreDetached(w)
        if (engine.owned(w)) engine.park(w, false)
        else if (w.minimized) w.minimized = false
        schedule()
    }
    function previousStage() {
        if (!pinnedWindows.length) return request(next, null)
        const strip = stripFor(WM.Workspace.activeScreen)
        if (!strip) return
        const previous = engine.savedGroups(strip.orderScope)
            .find(row => !row.some(w => strip.foreground.includes(w)) &&
                         row.some(w => !isPinned(w) && normal(w)))
        if (previous) request(select, previous.find(w => !isPinned(w) && normal(w)))
    }
    function cycleWindow(direction) {
        if (!running || locked || applying || movingWindow || fileDrag.active || overviewScreen) return
        const active = owner(WM.Workspace.activeWindow)
        const strip = stripFor(active?.output || WM.Workspace.activeScreen)
        const secondary = comparison?.secondary || []
        const group = (secondary.includes(active) ? secondary : strip?.foreground || [])
            .filter(w => normal(w) && !w.minimized)
        if (group.length < 2) return
        if (!sameMembers(cycleOrder, group)) cycleOrder = group
        const index = cycleOrder.indexOf(active)
        const nextIndex = index < 0 ? (direction > 0 ? 0 : cycleOrder.length - 1) :
            (index + direction + cycleOrder.length) % cycleOrder.length
        WM.Workspace.activeWindow = cycleOrder[nextIndex]
    }
    function sameMembers(a, b) {
        return a.length === b.length && a.every(w => b.includes(w))
    }
    function stageMembers(w, strip = stripFor(w?.output)) {
        if (!normal(w) || !strip || !includesScreen(strip.output)) return []
        const row = engine.savedGroups(strip.orderScope).find(group => group.includes(w))
        return row?.filter(member => normal(member) && member.output === strip.output && !isPinned(member)) || []
    }
    function comparisonPlan(w, strip) {
        if (!normal(w) || !strip || !strip.foreground.length || strip.foreground.includes(w) || isPinned(w) ||
            strip.fullscreen || w.fullScreen || movingWindow || fileDrag.active || comparison) return null
        const primary = strip.foreground.slice()
        const secondary = stageMembers(w, strip)
        if (!secondary.length) return null
        const desk = WM.Workspace.currentDesktopForScreen(strip.output)
        const activity = WM.Workspace.currentActivity
        if (![...primary, ...secondary].every(w => w.desktops.includes(desk) &&
            (!w.activities.length || w.activities.includes(activity)))) return null
        const area = strip.area
        const inset = strip.thickness + 12
        const x = area.x + (edge === 0 ? inset : 0)
        const y = area.y + (edge === 2 ? inset : 0)
        const width = area.width - (strip.horizontal ? 0 : inset)
        const height = area.height - (strip.horizontal ? inset : 0)
        const leftWidth = Math.floor(width / 2)
        const left = strip.comparisonLayout(primary, Qt.rect(x, y, leftWidth, height))
        const right = strip.comparisonLayout(secondary, Qt.rect(x + leftWidth, y, width - leftWidth, height))
        return left && right ? { primary, secondary, layout: left.concat(right) } : null
    }
    function compareWith(w) {
        if (!running || locked) return
        const strip = stripFor(w?.output)
        const plan = comparisonPlan(w, strip)
        if (!plan) return
        const { primary, secondary, layout } = plan
        closeOverview()
        const placement = layout.map(({ window }) => ({
            window, frame: Qt.rect(window.x, window.y, window.width, window.height),
            restored: engine.restoredFrame(window), maximized: window.maximizeMode, tile: window.tile
        }))
        comparison = {
            screen: strip.output, scope: strip.orderScope, primary, secondary, layout, placement,
            focus: primary.includes(owner(WM.Workspace.activeWindow)) ? WM.Workspace.activeWindow : primary[0]
        }
        strip.clearLift()
        schedule()
    }
    function comparingWindow(w) {
        return !!comparison && (comparison.primary.includes(w) || comparison.secondary.includes(w))
    }
    function closeComparison(refocus = true, except = null) {
        const saved = comparison
        if (!saved) return
        const wasApplying = applying
        applying = true
        comparison = null
        try {
            for (const { window, frame, restored, maximized, tile } of saved.placement) {
                if (!window || window === except || window.deleted || window.fullScreen || window.move ||
                    window.resize || window.output !== saved.screen) continue
                if (saved.layout) continue
                if (tile) {
                    window.frameGeometry = restored.width > 0 ? restored : frame
                    window.tile = tile
                } else if (maximized)
                    engine.restoreMaximize(window, maximized, restored.width > 0 ? restored : frame)
                else window.frameGeometry = frame
            }
            if (refocus && saved.focus && !saved.focus.deleted && !saved.focus.minimized)
                WM.Workspace.activeWindow = saved.focus
        } finally {
            applying = wasApplying
        }
        schedule()
    }
    function hiddenByDesktop(w) { return engine.hiddenByDesktop(w) }
    function windowOnWorkspace(w) {
        if (!w.output) return false
        const desk = WM.Workspace.currentDesktop
        const activity = WM.Workspace.currentActivity
        return (w.onAllDesktops || w.desktops.includes(WM.Workspace.currentDesktopForScreen(w.output) || desk)) &&
            (!w.activities.length || w.activities.includes(activity))
    }
    function inScope(w, desk, activity) {
        return (!limitDesktops || w.desktops.includes(desk)) &&
            (!limitActivities || !w.activities.length || w.activities.includes(activity))
    }
    function scopeKey(output, desk, activity) {
        return JSON.stringify([output.name, limitDesktops ? desk.id : null, limitActivities ? activity : null])
    }
    function appKey(w) {
        return w.desktopFileName || w.resourceClass || ""
    }
    function openAppOverview(w) {
        if (!normal(w) || !running || locked || fileDrag.active) return
        const app = appKey(w)
        if (!app) return request(select, w)
        overviewApp = app
        overviewTitle = engine.appLabel(app)
        overviewScreen = w.output.name
        updateOverview()
    }
    function owner(w) {
        for (let i = 0; i < 16 && w && w.transientFor; ++i)
            w = w.transientFor
        return w
    }
    function schedule() {
        if (running && !locked && !applying) Qt.callLater(root.refresh)
    }
    function request(action, w, source = null) {
        if (!running || locked || applying || (action === detach && isPinned(w))) return
        closeComparison(false)
        command = action
        pending = w
        pendingSource = source
        schedule()
    }
    function stripFor(output) {
        for (let i = 0; i < strips.count; ++i) {
            const strip = strips.objectAt(i)
            if (strip && strip.output === output) return strip
        }
        return null
    }
    function anyStrip(predicate) {
        for (let i = 0; i < strips.count; ++i) {
            const strip = strips.objectAt(i)
            if (strip && predicate(strip)) return true
        }
        return false
    }
    function offerDrop() {
        if (!fileDrag.active) return
        for (let i = 0; i < strips.count; ++i) {
            const strip = strips.objectAt(i)
            if (!strip?.showExternalDrop) continue
            fileDrag.offer(strip.output.name, strip.externalTargets())
            return
        }
        fileDrag.offer("", [])
    }
    function openFileStage(strip, target) {
        if (!fileDrag.active || !normal(target) || fileDrag.panelTask) return
        const screen = strip.output
        if (!springStages.has(screen.name)) {
            const desk = WM.Workspace.currentDesktopForScreen(screen)
            springStages.set(screen.name, {
                desktop: desk, activity: WM.Workspace.currentActivity,
                windows: strip.foreground.slice()
            })
        }
        request(select, target)
    }
    function finishFileSpring(dropped) {
        if (!dropped && running && !locked && springStages.size) {
            fileReturn = { screens: new Map(springStages), focus: springFocus }
            schedule()
        }
        springStages.clear()
        springFocus = null
    }
    function acceptPanelDrop(drop) {
        if (!running || locked) return
        const output = WM.Workspace.screens.find(screen => screen.name === drop.screen)
        if (!output || !includesScreen(output)) return
        const target = drop.target && clients.find(w => String(w.internalId) === drop.target)
        if (drop.target && (!normal(target) || target.output !== output || !engine.owned(target))) return
        const source = drop.task && clients.find(w => String(w.internalId) === drop.task)
        if (normal(source)) return placePanelWindow(source, target, output)
        const urls = drop.urls || []
        const id = fileDrag.launcher(drop.launcher || (urls.length === 1 ? urls[0] : ""))
        if (!id) {
            if (openTextDrops && !drop.task) fileDrag.openText(urls)
            return
        }
        const existing = WM.Workspace.stackingOrder.slice().reverse().find(w =>
            normal(w) && appKey(w).replace(/\.desktop$/, "") === id)
        if (existing) return placePanelWindow(existing, target, output)
        pendingLaunch = { id, target, output }
        launchTimeout.restart()
        if (!fileDrag.launch(id)) pendingLaunch = null
    }
    function matchPanelLaunch(w) {
        const launch = pendingLaunch
        if (!launch || !normal(w) || appKey(w).replace(/\.desktop$/, "") !== launch.id) return
        pendingLaunch = null
        launchTimeout.stop()
        if (!launch.target || (normal(launch.target) && launch.target.output === launch.output))
            placePanelWindow(w, launch.target, launch.output)
    }
    function placePanelWindow(w, target, output) {
        if (!running || locked || !normal(w) || !includesScreen(output) || w === target) return
        if (w.minimized && !engine.owned(w)) w.minimized = false
        if (target) return transferOverview(w, target)
        if (w.output !== output) WM.Workspace.sendClientToScreen(w, output)
        const desk = WM.Workspace.currentDesktopForScreen(output)
        if (desk && !w.desktops.includes(desk)) w.desktops = [desk]
        if (w.activities.length && !w.activities.includes(WM.Workspace.currentActivity))
            w.activities = [WM.Workspace.currentActivity]
        request(detach, w, w)
    }
    Timer {
        id: launchTimeout
        interval: 8000
        onTriggered: root.pendingLaunch = null
    }
    function escapeInteractions() {
        if (movingWindow || fileDrag.active) return cancelInteractions()
        if (comparison) return closeComparison()
        for (let i = 0; i < strips.count; ++i) {
            const strip = strips.objectAt(i)
            if (strip?.dragging) strip.cancelInteraction(true)
        }
    }
    function cancelInteractions() {
        closeComparison(false)
        launchTimeout.stop()
        pendingLaunch = null
        movingWindow = null
        command = 0
        pending = null
        pendingSource = null
        overviewTransfer = null
        transferTimeout.stop()
        closeOverview()
        fileDrag.cancelDrag()
        for (let i = 0; i < strips.count; ++i) strips.objectAt(i)?.cancelInteraction()
    }
    function rememberScope(scope, output) {
        if (!scopes.has(scope) && scopes.size >= 64) scopes.delete(scopes.keys().next().value)
        scopes.set(scope, output.name)
    }
    function moveStageTo(members, output) {
        const movable = members.filter(w => normal(w) && (w.output === output ||
            (w.moveableAcrossScreens && !w.move && !w.resize)))
        for (const w of movable)
            if (w.output !== output) WM.Workspace.sendClientToScreen(w, output)
        return movable
    }
    function syncOutputGroups() {
        const outputs = WM.Workspace.screenOrder.filter(output => output && WM.Workspace.screens.includes(output))
        const attached = outputs.map(output => output.name)
        if (attached.length === outputNames.length && attached.every(name => outputNames.includes(name))) return
        for (const name of outputNames) {
            if (attached.includes(name)) continue
            const saved = []
            for (const [scope, output] of scopes) {
                if (output !== name) continue
                for (const members of engine.savedGroups(scope)) {
                    const fallback = outputs.find(screen => includesScreen(screen) && members.some(w => w?.output === screen)) ||
                        outputs.find(screen => includesScreen(screen))
                    if (!fallback) continue
                    const moving = moveStageTo(members, fallback)
                    if (!moving.length) continue
                    const key = JSON.stringify(JSON.parse(scope).slice(1))
                    saved.push({ scope: key, members: moving, fallback: fallback.name })
                    migratingGroups.push({ scope: key, origin: name, destination: fallback.name, remaining: moving.slice() })
                }
            }
            disconnected.set(name, saved)
            if (disconnected.size > 16) disconnected.delete(disconnected.keys().next().value)
        }
        for (const output of outputs) {
            const saved = disconnected.get(output.name)
            if (!saved) continue
            disconnected.delete(output.name)
            migratingGroups = migratingGroups.filter(row => row.origin !== output.name)
            for (const row of saved) {
                const fallback = outputs.find(screen => screen.name === row.fallback)
                const destination = returnToDisplay ? output : fallback
                if (!destination) continue
                // An explicit move to a third screen takes precedence.
                const members = row.members.filter(w => w?.output === output || w?.output === fallback)
                const moving = moveStageTo(members, destination)
                if (moving.length)
                    migratingGroups.push({ scope: row.scope, origin: output.name,
                        destination: destination.name, remaining: moving })
            }
        }
        if (migratingGroups.length > 256) migratingGroups = migratingGroups.slice(-256)
        outputNames = attached
    }
    function relocatedGroups(screen, scope, local) {
        if (!migratingGroups.length) return []
        const key = JSON.stringify(JSON.parse(scope).slice(1))
        const claimed = new Set()
        const result = []
        for (const row of migratingGroups) {
            row.remaining = row.remaining.filter(w => normal(w) && (!w.minimized || engine.owned(w)))
            if (row.scope !== key || row.destination !== screen.name || !row.remaining.length ||
                !row.remaining.every(w => local.includes(w))) continue
            const matching = row.remaining.filter(w => !claimed.has(w))
            for (const w of matching) claimed.add(w)
            row.remaining = []
            if (matching.length) result.push(matching)
        }
        migratingGroups = migratingGroups.filter(row => row.remaining.length)
        return result
    }
    function outputChanged() {
        cancelInteractions()
        schedule()
    }
    function toggleOverview(output = WM.Workspace.activeScreen) {
        if (overviewScreen) return closeOverview()
        if (!running || locked || !output || movingWindow || fileDrag.active) return
        closeComparison()
        overviewScreen = output.name
        updateOverview()
    }
    function overviewFromTray() {
        const cursor = WM.Workspace.cursorPos
        const output = WM.Workspace.screens.find(screen => {
            const area = screen.geometry
            return cursor.x >= area.x && cursor.x < area.x + area.width &&
                cursor.y >= area.y && cursor.y < area.y + area.height
        })
        toggleOverview(output || WM.Workspace.activeScreen)
    }
    function closeOverview() {
        overviewScreen = ""
        overviewSections = []
        overviewApp = ""
        overviewTitle = ""
    }
    function updateOverview() {
        if (!overviewScreen) return
        const screens = WM.Workspace.screenOrder
        if (!screens.length) return closeOverview()
        if (!screens.some(output => output.name === overviewScreen)) overviewScreen = screens[0].name
        const activity = WM.Workspace.currentActivity
        const byOutput = new Map()
        for (const output of screens)
            byOutput.set(output, { desktop: WM.Workspace.currentDesktopForScreen(output), windows: new Set() })
        for (const w of clients) {
            if (!normal(w)) continue
            const local = byOutput.get(w.output)
            if (local && inScope(w, local.desktop, activity) && (!overviewApp || overviewApp === appKey(w)))
                local.windows.add(w)
        }
        const sections = screens.map(output => {
            const managed = includesScreen(output)
            const strip = stripFor(output)
            const local = byOutput.get(output).windows
            const active = managed && strip ? strip.foreground : []
            const groups = managed && strip ? strip.groups : []
            const grouped = new Set()
            const rows = []
            for (const row of [active, ...groups]) {
                const visible = row.filter(w => local.has(w))
                if (!visible.length) continue
                for (const w of visible) grouped.add(w)
                rows.push(visible)
            }
            for (const w of local)
                if (!grouped.has(w)) rows.push([w])
            const splitTargets = []
            if (managed && strip) {
                const splits = new Set()
                for (const row of engine.savedGroups(strip.orderScope)) {
                    const available = row.filter(w => !isPinned(w) && w?.output === output)
                    if (available.length > 1)
                        for (const w of available) splits.add(w)
                }
                for (const row of rows)
                    if (splits.has(row[0])) splitTargets.push(row[0])
            }
            const { x, y, width, height } = output.geometry
            return { name: output.name, geometry: Qt.rect(x, y, width, height), managed, active: active[0], rows, splitTargets }
        })
        // Replacing the model recreates the previews and can interrupt a drag.
        const previous = overviewSections
        if (sections.length !== previous.length || sections.some((section, i) => {
            const old = previous[i]
            return section.name !== old.name || section.geometry !== old.geometry || section.managed !== old.managed ||
                section.active !== old.active || section.rows.length !== old.rows.length ||
                !sameMembers(section.splitTargets, old.splitTargets) ||
                section.rows.some((row, j) => {
                    const prior = old.rows[j]
                    return row.length !== prior.length || row.some((w, k) => w !== prior[k])
                })
        })) overviewSections = sections
    }
    function activateOverview(w) {
        closeOverview()
        if (!normal(w)) return
        if (w.minimized && !engine.owned(w)) w.minimized = false
        if (includesScreen(w.output) && !isPinned(w)) request(select, w)
        else WM.Workspace.activeWindow = w
    }
    function transferOverview(w, target) {
        if (!normal(w) || !normal(target) || isPinned(w) || isPinned(target) ||
            target === w || !includesScreen(target.output)) return
        const strip = stripFor(target.output)
        if (!strip || [strip.foreground, ...strip.groups].some(row => row.includes(target) && row.includes(w))) return
        closeOverview()
        if (w.minimized && !engine.owned(w)) w.minimized = false
        overviewTransfer = { source: w, target, output: target.output }
        transferTimeout.restart()
        if (w.output !== target.output) WM.Workspace.sendClientToScreen(w, target.output)
        finishOverviewTransfer()
    }
    function finishOverviewTransfer() {
        if (!overviewTransfer) return
        const move = overviewTransfer
        if (!normal(move.source) || !normal(move.target) || move.target.output !== move.output) {
            overviewTransfer = null
            transferTimeout.stop()
            return
        }
        if (move.source.output !== move.output) return
        overviewTransfer = null
        transferTimeout.stop()
        const desk = WM.Workspace.currentDesktopForScreen(move.output)
        const targetDesk = move.target.desktops[0] || desk
        if (targetDesk && !move.source.desktops.includes(targetDesk)) move.source.desktops = [targetDesk]
        if (move.target.activities.length && move.source.activities.length &&
            !move.source.activities.some(a => move.target.activities.includes(a)))
            move.source.activities = move.target.activities
        request(dropWindow, move.target, move.source)
    }
    Timer {
        id: transferTimeout
        interval: 1000
        onTriggered: root.overviewTransfer = null
    }
    function popup(w) {
        return w && !w.deleted && !w.desktopWindow && !w.dock &&
            (w.appletPopup || w.popupWindow || w.popupMenu || w.dropdownMenu || w.menu ||
             (w.resourceClass === "plasmashell" && (w.skipTaskbar || w.dialog)))
    }
    function trackPopups() {
        const list = []
        for (const w of WM.Workspace.windows)
            if (popup(w)) list.push(w)
        popups = list
    }
    function trackPanels() {
        panels = WM.Workspace.windows.filter(w => w && w.dock && !w.deleted)
        schedule()
    }
    function railArea(screen, workArea, panels) {
        const bounds = screen.geometry
        let left = workArea.x
        let top = workArea.y
        let right = left + workArea.width
        let bottom = top + workArea.height
        for (const panel of panels) {
            if (panel.deleted || panel.hidden || panel.minimized || panel.output !== screen) continue
            const rect = panel.frameGeometry
            if (rect.width < 1 || rect.height < 1) continue
            // MaximizeArea includes reserved panels. Floating visible panels may
            // have no strut, so include their actual edge inset as well.
            const horizontal = rect.width >= rect.height
            const near = horizontal ? rect.y - bounds.y : rect.x - bounds.x
            const far = horizontal ? bounds.y + bounds.height - rect.y - rect.height :
                bounds.x + bounds.width - rect.x - rect.width
            if (Math.min(near, far) > Math.min(32, Math.max(12, horizontal ? rect.height : rect.width))) continue
            if (horizontal) {
                if (near <= far) top = Math.max(top, rect.y + rect.height)
                else bottom = Math.min(bottom, rect.y)
            } else {
                if (near <= far) left = Math.max(left, rect.x + rect.width)
                else right = Math.min(right, rect.x)
            }
        }
        return Qt.rect(left, top, Math.max(0, right - left), Math.max(0, bottom - top))
    }
    function finishMove(w, startOutput, point, original) {
        const tracked = movingWindow === w
        const strip = tracked ? stripFor(w.output) : null
        const canDrop = strip && strip.canDropWindow && normal(w) && !isPinned(w) && !w.maximizeMode && !w.tile &&
            (w.output !== startOutput || w.x !== original.x || w.y !== original.y)
        // Read the current targets before hiding the drag-only surfaces.
        const target = canDrop && strip.cardAt(point)
        const aside = canDrop && strip.overDetach(point)
        movingWindow = null
        if (!canDrop) return
        if (aside) {
            strip.revealed = false
            // Use the drop frame for the animation. On the same output,
            // restore the pre-drag placement when the window reopens.
            if (w.output === startOutput) detachedFrames.set(w, { screen: startOutput, rect: original })
            request(detach, w, w)
        } else if (target && target !== w && normal(target) && engine.owned(target)) {
            strip.revealed = false
            request(dropWindow, target, w)
        }
    }
    function alignForGroup(source, target) {
        if (source === target) return
        if (!limitDesktops && source.desktops[0] !== target.desktops[0]) source.desktops = target.desktops
        if (!limitActivities && target.activities.length &&
            source.activities.length && !source.activities.some(a => target.activities.includes(a)))
            source.activities = target.activities
    }
    function restoreDetached(w) {
        if (!detachedFrames.has(w)) return
        const saved = detachedFrames.get(w)
        detachedFrames.delete(w)
        if (!w || w.deleted || w.output !== saved.screen || !w.output || !w.moveable || w.move || w.resize || w.tile || w.maximizeMode)
            return
        const original = saved.rect
        const area = WM.Workspace.clientArea(WM.Workspace.MaximizeArea, w.output, WM.Workspace.currentDesktopForScreen(w.output))
        if (original.width > area.width || original.height > area.height) return
        w.frameGeometry = Qt.rect(Math.max(area.x, Math.min(original.x, area.x + area.width - original.width)),
                                  Math.max(area.y, Math.min(original.y, area.y + area.height - original.height)),
                                  original.width, original.height)
    }
    function beginModePlacement() {
        const windows = typeof engine?.setPlacementMode === "function" ? clients.slice() : []
        for (const w of windows) engine.setPlacementMode(w, true)
        for (let i = 0; i < strips.count; ++i) strips.objectAt(i)?.beginModePlacement()
        return windows
    }
    function endModePlacement(windows) {
        for (const w of windows) if (w && !w.deleted) engine.setPlacementMode(w, false)
        for (let i = 0; i < strips.count; ++i) strips.objectAt(i)?.endModePlacement()
    }
    function restoreAll() {
        for (const w of detachedFrames.keys()) restoreDetached(w)
        engine.restore()
        for (const w of pinnedWindows.slice()) unpin(w)
    }
    function track() {
        const list = []
        const attention = []
        for (const w of WM.Workspace.windows) {
            if (!w || w.deleted) continue
            if (w.normalWindow && !w.skipSwitcher) list.push(w)
            if ((w.normalWindow || w.dialog) && engine.clientWindow(w)) attention.push(w)
        }
        if (list.length !== clients.length || list.some((w, index) => w !== clients[index])) clients = list
        if (attention.length !== attentionClients.length || attention.some((w, i) => w !== attentionClients[i]))
            attentionClients = attention
        schedule()
    }
    function refresh() {
        if (!running || locked || applying) return
        applying = true
        const opening = starting
        const placement = opening ? beginModePlacement() : null
        try {
            starting = false
            const settings = opening && activationSettings && !activationSettings.deleted ? activationSettings : null
            const action = settings ? desktop : command
            const pendingTarget = settings || pending
            const source = pendingSource
            const returning = fileReturn
            fileReturn = null
            command = 0
            pending = null
            pendingSource = null
            syncOutputGroups()
            const activity = WM.Workspace.currentActivity
            const stack = WM.Workspace.stackingOrder
            const windowsByOutput = new Map()
            for (let i = stack.length - 1; i >= 0; --i) {
                const w = stack[i]
                if (!normal(w) || !includesScreen(w.output)) {
                    if (w && engine.owned(w)) {
                        restoreDetached(w)
                        engine.park(w, false)
                    }
                    continue
                }
                if (!w.minimized || engine.owned(w)) {
                    let local = windowsByOutput.get(w.output)
                    if (!local) {
                        local = []
                        windowsByOutput.set(w.output, local)
                    }
                    local.push(w)
                }
            }
            if (opening && separateOnStart) {
                engine.startWithSeparateWindows([].concat(...windowsByOutput.values()))
                scopes.clear()
                disconnected.clear()
                migratingGroups = []
                previousStack.clear()
                cycleOrder = []
            }
            for (let i = 0; i < strips.count; ++i) {
                const strip = strips.objectAt(i)
                if (!strip || !strip.output) continue
                const screen = strip.output
                if (!includesScreen(screen)) {
                    strip.groups = []
                    strip.foreground = []
                    strip.revealed = false
                    strip.clearLift()
                    continue
                }
                const desk = WM.Workspace.currentDesktopForScreen(screen)
                if (!desk) continue
                strip.area = railArea(screen, WM.Workspace.clientArea(WM.Workspace.MaximizeArea, screen, desk), panels)
                const local = (windowsByOutput.get(screen) || []).filter(w => inScope(w, desk, activity))
                let target = pendingTarget
                let op = (target ? target.output : WM.Workspace.activeScreen) === screen ? action : 0
                const snapshot = returning?.screens.get(screen.name)
                if (snapshot && snapshot.desktop === desk && snapshot.activity === activity) {
                    target = snapshot.windows.find(w => local.includes(w) && !isPinned(w))
                    op = target ? select : snapshot.windows.length ? 0 : desktop
                }
                const scope = scopeKey(screen, desk, activity)
                if (op === dropWindow && local.includes(source) && local.includes(target))
                    alignForGroup(source, target)
                if ((op === join || op === joinAndTile) && local.includes(target) && strip.foreground.length)
                    alignForGroup(target, strip.foreground[0])
                // Select a parked drag source inside the same reconciliation.
                const selectSource = ((op === dropWindow && local.includes(target)) || (op === detach && source === target)) &&
                    local.includes(source) && !strip.foreground.includes(source)
                const groupContexts = limitDesktops && limitActivities ? [] : local.map(w =>
                    JSON.stringify([limitDesktops ? null : w.desktops.map(d => d.id),
                        limitActivities ? null : w.activities.slice().sort()]))
                rememberScope(scope, screen)
                const relocated = relocatedGroups(screen, scope, local)
                const groups = engine.plan(scope, local, single, op === joinAndTile ? join : op, target, source, selectSource, groupContexts, relocated)
                const front = pinnedWindows.length ? groups[0].filter(w => !isPinned(w)) : groups[0]
                let secondary = []
                if (comparison?.screen === screen) {
                    const members = stageMembers(comparison.secondary[0], strip)
                    if (scope !== comparison.scope || !sameMembers(front, comparison.primary) ||
                        !sameMembers(members, comparison.secondary) || !members.every(w => local.includes(w)))
                        closeComparison(false)
                    else secondary = comparison.secondary
                }
                const shown = front.concat(secondary)
                const rows = groups.slice(1)
                const cards = strip.ordered(pinnedWindows.length || secondary.length ?
                    rows.map(row => row.filter(w => !isPinned(w) && !secondary.includes(w)))
                        .filter(row => row.length) : rows, scope)
                const before = strip.groups
                const oldStart = strip.start
                const oldTop = strip.contentTop
                // Save the rendered source before count, footer or row reflow changes it.
                let origins = null
                for (const w of shown) {
                    if (!engine.owned(w)) continue
                    const card = strip.findCard(w)
                    if (!card) continue
                    if (!origins) origins = new Map()
                    origins.set(w, card.quad(w))
                }
                if (before.length !== cards.length || cards.some((row, index) => !strip.sameRow(row, before[index])))
                    strip.groups = cards
                if (op && !strip.customOrder) strip.offset = 0
                const previous = strip.foreground
                const switching = !strip.sameRow(front, previous)
                if (switching) {
                    for (const w of previous)
                        if (!front.includes(w) && !w.deleted) previousStack.set(w, stack.indexOf(w))
                    strip.foreground = front
                }
                // Restore the new group before minimizing the old one. This avoids
                // KWin assigning focus to an unrelated client during the switch.
                for (let j = shown.length - 1; j >= 0; --j) {
                    const w = shown[j]
                    if (!secondary.length) restoreDetached(w)
                    if (!secondary.length && center && front.length === 1 && engine.firstPlacement(w) && !opening)
                        strip.centerWindow(w)
                    if (!engine.owned(w)) continue
                    if (opening) {
                        engine.prepareFlight(w, w.frameGeometry, 0, motionCurve)
                        engine.park(w, false)
                    } else {
                        strip.setDestination(before, w, oldStart, oldTop, origins?.get(w))
                        strip.acceptFlight(engine.park(w, false))
                        strip.depart(w)
                    }
                }
                if (switching && front.length > 1 && front.some(w => !previous.includes(w))) {
                    const order = front.filter(w => previousStack.has(w))
                        .sort((a, b) => previousStack.get(a) - previousStack.get(b))
                    for (const w of order) WM.Workspace.raiseWindow(w)
                }
                for (const group of cards) {
                    for (const w of group) {
                        if (w.minimized) continue
                        if (opening) {
                            engine.prepareFlight(w, w.frameGeometry, 0, motionCurve)
                            engine.park(w, true)
                        } else {
                            strip.setDestination(cards, w)
                            strip.acceptFlight(engine.park(w, true))
                            strip.arrive(w)
                        }
                    }
                }
                if (secondary.length && comparison.layout) {
                    for (const { window, rect } of comparison.layout) {
                        if (window.tile) window.tile = null
                        if (window.maximizeMode) window.setMaximize(false, false)
                        window.frameGeometry = rect
                    }
                    comparison.layout = null
                    if (comparison.focus && !comparison.focus.deleted)
                        WM.Workspace.activeWindow = comparison.focus
                }
                strip.ukeStageFlight = false
                if ((op === joinAndTile || (op === dropWindow && tileOnAdd && front.includes(source))) &&
                    front.includes(target) && front.length > 1)
                    strip.arrange(front, previous)
                if (op && front.length && (op !== splitStage || previous.includes(pendingTarget)) &&
                    (op !== select || owner(WM.Workspace.activeWindow) !== front[0]))
                    WM.Workspace.activeWindow = front[0]
            }
            const focus = returning?.focus
            if (normal(focus) && !focus.minimized && focus.output &&
                inScope(focus, WM.Workspace.currentDesktopForScreen(focus.output), activity))
                WM.Workspace.activeWindow = focus
        } finally {
            if (placement) endModePlacement(placement)
            applying = false
        }
        updateOverview()
    }
    function toggle() {
        if (locked) return
        const placement = beginModePlacement()
        try {
            running = !running
            cancelInteractions()
            activationSettings = null
            if (running) {
                starting = true
                request(select, owner(WM.Workspace.activeWindow))
            } else {
                restoreAll()
            }
        } finally {
            endModePlacement(placement)
        }
    }
    WM.ScreenEdgeHandler {
        id: touchEdgeHandler
        edge: [WM.ScreenEdgeHandler.LeftEdge, WM.ScreenEdgeHandler.RightEdge,
               WM.ScreenEdgeHandler.TopEdge, WM.ScreenEdgeHandler.BottomEdge][root.edge]
        mode: WM.ScreenEdgeHandler.Touch
        enabled: {
            if (!root.running || root.locked || !root.touchEdge) return false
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
        model: WM.Workspace.screens
        delegate: Connections {
            required property var modelData
            target: modelData
            function onGeometryChanged() { Qt.callLater(root.outputChanged) }
        }
    }
    Instantiator {
        id: attentionOutlines
        model: root.attentionWindows
        delegate: AttentionWindow {
            required property var modelData
            controller: root
            client: modelData
        }
    }
    Instantiator {
        id: clientObservers
        active: root.running && !root.locked
        model: root.clients
        delegate: Connections {
            required property var modelData
            property bool wasMoving: false
            property rect original
            property var startOutput
            target: modelData
            function onMinimizedChanged() {
                if (!modelData || root.applying) return
                if (root.comparingWindow(modelData)) root.closeComparison(false)
                if (!modelData.minimized && engine.owned(modelData))
                    root.request(root.select, modelData)
                else root.schedule()
            }
            function onInteractiveMoveResizeStarted() {
                if (root.comparingWindow(modelData)) root.closeComparison(false, modelData)
                wasMoving = root.running && !root.locked && modelData.move && root.normal(modelData) && !root.isPinned(modelData) && !modelData.fullScreen
                if (!wasMoving) return
                startOutput = modelData.output
                root.movePoint = WM.Workspace.cursorPos
                root.movingWindow = modelData
                original = Qt.rect(modelData.x, modelData.y, modelData.width, modelData.height)
            }
            function onInteractiveMoveResizeFinished() {
                if (wasMoving) root.finishMove(modelData, startOutput, WM.Workspace.cursorPos, original)
                wasMoving = false
                startOutput = null
            }
            function onOutputChanged() {
                if (root.overviewTransfer && root.overviewTransfer.source === modelData)
                    Qt.callLater(root.finishOverviewTransfer)
                root.schedule()
            }
            function onDesktopFileNameChanged() {
                if (root.pendingLaunch) Qt.callLater(root.matchPanelLaunch, modelData)
            }
            function onDesktopsChanged() { root.schedule() }
            function onActivitiesChanged() { root.schedule() }
            function onKeepAboveChanged() {
                if (!modelData.keepAbove && root.isPinned(modelData)) root.unpin(modelData)
                else root.schedule()
            }
            function onSkipTaskbarChanged() { root.schedule() }
            function onSkipSwitcherChanged() { root.schedule() }
            function onFullScreenChanged() {
                if (root.comparingWindow(modelData)) root.closeComparison(false, modelData)
                root.schedule()
            }
        }
    }
    Instantiator {
        active: root.running && !root.locked
        model: root.panels
        delegate: Connections {
            required property var modelData
            target: modelData
            function onFrameGeometryChanged() { root.schedule() }
            function onOutputChanged() { root.schedule() }
            function onHiddenChanged() { root.schedule() }
            function onMinimizedChanged() { root.schedule() }
        }
    }
    Connections {
        target: WM.Workspace
        enabled: root.running && !root.locked && (!!root.movingWindow || root.anyStrip(strip => strip.trackCursor))
        function onCursorPosChanged() {
            const point = WM.Workspace.cursorPos
            if (root.movingWindow) root.movePoint = point
            for (let i = 0; i < strips.count; ++i) {
                const strip = strips.objectAt(i)
                if (strip?.trackCursor) strip.revealForPointer(point)
            }
        }
    }
    Connections {
        target: WM.Workspace
        function onWindowAdded(w) {
            if (w.dock) Qt.callLater(root.trackPanels)
            if (root.popup(w)) Qt.callLater(root.trackPopups)
            if (w.normalWindow || w.dialog) Qt.callLater(root.track)
            if (w.normalWindow && !w.skipSwitcher && root.pendingLaunch)
                Qt.callLater(root.matchPanelLaunch, w)
        }
        function onWindowRemoved(w) {
            if (root.activationSettings === w) root.activationSettings = null
            if (root.comparingWindow(w)) root.closeComparison(false, w)
            if (root.cycleOrder.includes(w)) root.cycleOrder = []
            root.detachedFrames.delete(w)
            root.previousStack.delete(w)
            if (root.isPinned(w)) root.pinnedWindows = root.pinnedWindows.filter(member => member !== w)
            for (const group of root.migratingGroups) group.remaining = group.remaining.filter(member => member !== w)
            for (const rows of root.disconnected.values())
                for (const row of rows) row.members = row.members.filter(member => member !== w)
            if (root.panels.includes(w)) Qt.callLater(root.trackPanels)
            if (root.popups.includes(w)) Qt.callLater(root.trackPopups)
            if (root.attentionClients.includes(w)) Qt.callLater(root.track)
            if (root.clients.includes(w)) {
                if (root.movingWindow === w || root.overviewTransfer?.source === w || root.overviewTransfer?.target === w ||
                    root.anyStrip(strip => strip.dragging || strip.fileTarget === w)) root.cancelInteractions()
                Qt.callLater(root.track)
            }
        }
        function onWindowActivated(w) {
            if (root.applying || !root.running || !w) return
            const parent = root.owner(w)
            if (root.comparingWindow(parent)) return
            if (root.normal(parent) && !root.isPinned(parent)) root.request(root.select, parent)
            else if (w.desktopWindow && root.desktopClick) root.request(root.desktop, w)
        }
        function onCurrentDesktopChanged() { root.request(root.select, root.owner(WM.Workspace.activeWindow)) }
        function onCurrentActivityChanged() { root.request(root.select, root.owner(WM.Workspace.activeWindow)) }
        function onScreenOrderChanged() { Qt.callLater(root.outputChanged) }
        function onScreensChanged() { Qt.callLater(root.outputChanged) }
        function onVirtualScreenGeometryChanged() { Qt.callLater(root.outputChanged) }
    }
    WM.ShortcutHandler {
        name: "UkeStageToggle"
        text: "KStage — Toggle"
        sequence: ""
        onActivated: root.toggle()
    }
    WM.ShortcutHandler {
        name: "UkeStageNext"
        text: "KStage — Previous group"
        sequence: ""
        onActivated: root.previousStage()
    }
    WM.ShortcutHandler {
        name: "UkeStageDetach"
        text: "KStage — Move window to the strip"
        sequence: ""
        onActivated: root.request(root.detach, root.owner(WM.Workspace.activeWindow))
    }
    WM.ShortcutHandler {
        name: "UkeStageOverview"
        text: "KStage — All Stages"
        sequence: ""
        onActivated: root.toggleOverview()
    }
    WM.ShortcutHandler {
        name: "UkeStagePin"
        text: "KStage — Keep window visible"
        sequence: ""
        onActivated: root.togglePin(root.owner(WM.Workspace.activeWindow))
    }
    WM.ShortcutHandler {
        name: "UkeStageWindowNext"
        text: "KStage — Next window in Stage"
        sequence: ""
        onActivated: root.cycleWindow(1)
    }
    WM.ShortcutHandler {
        name: "UkeStageWindowPrevious"
        text: "KStage — Previous window in Stage"
        sequence: ""
        onActivated: root.cycleWindow(-1)
    }
    Component.onCompleted: {
        engine.retireLegacyKeys()
        configure()
        trackPopups()
        trackPanels()
        track()
        const active = owner(WM.Workspace.activeWindow)
        if (isSettingsWindow(active)) activationSettings = active
        request(select, active)
    }
    Component.onDestruction: {
        const placement = beginModePlacement()
        try {
            running = false
            closeComparison(false)
            restoreAll()
        } finally {
            endModePlacement(placement)
        }
    }
}
