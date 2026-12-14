// SPDX-License-Identifier: MIT
import QtQuick
import org.kde.kwin as WM

Loader {
    id: test
    source: "Stage.qml"
    property int step: 0
    property var first
    property var second
    property var third
    property var visited: []
    property rect firstFrame
    property rect thirdFrame
    property var maximizedMode

    function frame(window) {
        return Qt.rect(window.x, window.y, window.width, window.height)
    }
    function check(ok, name) {
        if (!ok) {
            timer.stop()
            console.warn("STAGE-FAIL", name)
            throw Error(name)
        }
        console.warn("STAGE-PASS", name)
    }

    Timer {
        id: timer
        interval: 350
        repeat: true
        running: test.status === Loader.Ready
        onTriggered: {
            const root = test.item
            if (root.clients.length !== 3) return
            const strip = root.stripFor(WM.Workspace.screenOrder[0])
            if (!strip) return
            const active = root.owner(WM.Workspace.activeWindow)
            switch (test.step++) {
            case 0:
                [test.first, test.second, test.third] = root.clients
                root.request(root.select, test.first)
                break
            case 1:
                root.request(root.joinAndTile, test.second)
                break
            case 2:
                root.request(root.joinAndTile, test.third)
                break
            case 3:
                test.check(strip.foreground.length === 3, "split-starts-with-group")
                test.visited = [active]
                root.cycleWindow(1)
                break
            case 4:
                test.visited.push(active)
                root.cycleWindow(1)
                break
            case 5:
                test.visited.push(active)
                test.check(new Set(test.visited).size === 3 && strip.foreground.length === 3, "cycle-all-three-windows")
                root.cycleWindow(-1)
                break
            case 6:
                test.check(active === test.visited[1], "cycle-backward")
                root.request(root.splitStage, active)
                break
            case 7:
                test.check(root.clients.length === 3 && strip.foreground[0] === active &&
                           strip.foreground.length === 1 && strip.groups.length === 2 &&
                           strip.groups.every(row => row.length === 1), "split-keeps-active-and-open-windows")
                root.request(root.select, test.first)
                break
            case 8:
                root.request(root.joinAndTile, test.second)
                break
            case 9:
                test.firstFrame = test.frame(test.first)
                test.thirdFrame = test.frame(test.third)
                strip.showActions(test.third, 30)
                strip.testMenu.invoke(-5)
                break
            case 10:
                test.check(root.comparison && root.stageMembers(test.first).length === 2 &&
                           root.stageMembers(test.third).length === 1, "compare-keeps-groups-separate")
                test.check(!test.first.minimized && !test.second.minimized && !test.third.minimized &&
                           Math.max(test.first.x + test.first.width, test.second.x + test.second.width) <= test.third.x,
                           "compare-displays-both-groups-side-by-side")
                WM.Workspace.activeWindow = test.third
                break
            case 11:
                test.check(root.comparison && strip.foreground.includes(test.first) && active === test.third,
                           "focus-secondary-keeps-comparison")
                root.escapeInteractions()
                break
            case 12:
                test.check(!root.comparison && test.third.minimized && strip.foreground.includes(active) &&
                           test.firstFrame === test.frame(test.first) && test.thirdFrame === test.frame(test.third),
                           "escape-restores-geometry-and-focus")
                test.first.setMaximize(true, true)
                break
            case 13:
                test.maximizedMode = test.first.maximizeMode
                test.check(test.maximizedMode !== 0, "comparison-with-maximized-window")
                root.compareWith(test.third)
                break
            case 14:
                test.check(root.comparison && !test.first.maximizeMode && !test.third.minimized, "compare-unmaximizes-temporarily")
                strip.testPark.park()
                break
            case 15:
                test.check(!root.comparison && test.third.minimized && test.first.maximizeMode === test.maximizedMode,
                           "footer-restores-maximize")
                test.first.setMaximize(false, false)
                break
            case 16:
                test.check(test.frame(test.first) === test.firstFrame, "comparison-restores-unmaximized-frame")
                root.compareWith(test.third)
                break
            case 17:
                test.check(!!root.comparison, "comparison-can-reopen")
                root.toggle()
                break
            case 18:
                test.check(!root.comparison && !test.third.minimized && test.thirdFrame === test.frame(test.third),
                           "pause-restores-layout")
                timer.stop()
                test.active = false
                test.check(true, "unload")
                break
            }
        }
    }
}
