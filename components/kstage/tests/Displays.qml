// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import org.kde.kwin as WM

Loader {
    id: test
    source: "Stage.qml"
    property int step: 0
    SignalSpy { id: targetChanges; signalName: "destinationChanged" }
    function check(ok, name) {
        if (!ok) {
            timer.stop()
            console.warn("STAGE-FAIL", name)
            throw new Error(name)
        }
        console.warn("STAGE-PASS", name)
    }
    Timer {
        id: timer
        interval: 400
        repeat: true
        running: test.status === Loader.Ready
        onTriggered: {
            const root = test.item
            if (root.clients.length !== 3 || root.testStrips.count !== 2) return
            const a = root.testStrips.objectAt(0)
            const b = root.testStrips.objectAt(1)
            const first = WM.Workspace.screenOrder[0]
            const second = WM.Workspace.screenOrder[1]
            const target = a.output === first ? a : b
            const other = target === a ? b : a
            function choose(name) {
                root.display = name
                root.schedule()
            }
            switch (test.step++) {
            case 0:
                test.check(first !== second && root.includesScreen(first) && root.includesScreen(second), "all-outputs")
                for (const w of root.clients) WM.Workspace.sendClientToScreen(w, first)
                break
            case 1:
                choose("primary")
                root.request(root.select, root.clients[0])
                break
            case 2:
                test.check(target.available && !other.available && root.includesScreen(first) &&
                           !root.includesScreen(second), "primary-only")
                choose(second.name)
                break
            case 3:
                test.check(!target.available && root.clients.every(w => !w.minimized), "restore-excluded")
                for (const w of root.clients) WM.Workspace.sendClientToScreen(w, second)
                break
            case 4:
                root.request(root.select, root.clients[0])
                break
            case 5:
                test.check(!target.available && other.available && root.clients.filter(w => w.minimized).length === 2,
                           "named-connector")
                choose("unplugged-test-output")
                break
            case 6:
                test.check(root.includesScreen(WM.Workspace.screenOrder[0]) &&
                           !root.includesScreen(WM.Workspace.screenOrder[1]), "disconnected-uses-primary")
                choose("all")
                break
            case 7:
                test.check(other.available && root.includesScreen(first), "restore-all")
                choose(second.name)
                WM.Workspace.sendClientToScreen(root.clients[0], first)
                break
            case 8:
                test.check(!target.available && other.available, "overview-single-strip")
                root.movingWindow = root.clients[0]
                other.revealByTouch()
                root.outputChanged()
                test.check(!root.movingWindow && !root.overviewTransfer && !other.revealed,
                           "output-change-cancels-drag")
                root.toggleOverview(second)
                break
            case 9: {
                const sections = root.overviewSections
                const excluded = sections.find(section => section.name === first.name)
                const enabled = sections.find(section => section.name === second.name)
                const view = test.testScene.viewForScreen(second)
                test.check(sections.length === 2 && excluded.rows.some(row => row.includes(root.clients[0])) &&
                           !excluded.managed && enabled.managed && enabled.rows.reduce((count, row) => count + row.length, 0) === 2,
                           "overview-includes-excluded-output")
                test.check(view && view.rootItem.primary && test.testScene.visible, "overview-on-selected-screen")
                const source = root.clients[0]
                const destination = enabled.rows[0][0]
                const overview = view.rootItem
                function matches(rect, screen) {
                    const { x, y, width, height } = screen.geometry
                    return rect.x === x && rect.y === y && rect.width === width && rect.height === height
                }
                test.check(matches(excluded.geometry, first) && matches(enabled.geometry, second) &&
                           overview.testDisplayMap.visible && overview.testDisplayMap.here === second.name &&
                           overview.testDisplayMap.displays.length === 2, "overview-shows-display-topology")
                test.check(overview.testSections.itemAt(sections.indexOf(enabled)).current &&
                           !overview.testSections.itemAt(sections.indexOf(excluded)).current,
                           "overview-distinguishes-other-display")
                const section = overview.testSections.itemAt(sections.indexOf(enabled))
                const card = section.cards.itemAt(0)
                const point = card.mapToItem(overview, card.width / 2, card.height / 2)
                targetChanges.target = overview
                overview.move(point, source)
                overview.move(Qt.point(point.x + 1, point.y + 1), source)
                root.updateOverview()
                test.check(root.overviewSections === sections && overview.destination === card &&
                           section.cards.itemAt(0) === card && targetChanges.count === 1,
                           "overview-keeps-unchanged-drop-target")
                targetChanges.target = null
                root.display = "all"
                root.updateOverview()
                test.check(root.overviewSections !== sections && root.overviewSections.every(section => section.managed),
                           "overview-updates-output-availability")
                root.display = second.name
                root.transferOverview(source, destination)
                break
            }
            case 10:
                test.check(!root.overviewScreen && root.clients[0].output === second &&
                           other.foreground.includes(root.clients[0]) && other.foreground.length === 2,
                           "overview-moves-window-between-outputs")
                timer.stop()
                console.warn("STAGE-PASS unload")
                test.active = false
            }
        }
    }
}
