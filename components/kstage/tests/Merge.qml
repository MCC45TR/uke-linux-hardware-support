// SPDX-License-Identifier: MIT
import QtQuick
import QtTest

Loader {
    id: test
    source: "Stage.qml"
    property var sourceWindow
    property var destination
    property var current
    property var touch
    property rect originalGeometry
    property rect parkedGeometry
    property rect activeGeometry
    property var activeWindow
    property int step: -5
    TestEvent { id: events }
    function geometry(w) { return Qt.rect(w.x, w.y, w.width, w.height) }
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
        interval: 275
        repeat: true
        running: test.status === Loader.Ready
        onTriggered: {
            const root = test.item
            const strip = root.testStrips.objectAt(0)
            if (root.clients.length !== 3 || !strip) return
            const surface = strip.contentItem
            function targetPoint(index) {
                const row = Math.min(strip.start + index, strip.rowLayout.length - 1)
                const box = strip.rowBox(row, 42, 0)
                return strip.projectPoint(box.x + box.width / 2, box.y + box.height / 2)
            }
            const firstPoint = targetPoint(0)
            const secondPoint = targetPoint(1)
            switch (test.step++) {
            case -5:
                strip.revealByTouch()
                break
            case -4:
                root.sharedTilt = false
                break
            case -3:
                test.check(strip.testViewport.transform[0].angle === 0 &&
                           strip.findCard(strip.groups[0][0]).testPile.transform[0].angle === 44 &&
                           strip.findCard(strip.groups[1][0]).testPile.transform[0].angle === 44,
                           "individual-perspective")
                root.flat = true
                break
            case -2:
                test.check(strip.testViewport.transform[0].angle === 0 &&
                           strip.findCard(strip.groups[0][0]).testPile.transform[0].angle === 0,
                           "parallel-perspective")
                root.flat = false
                root.sharedTilt = true
                break
            case 0:
                strip.revealByTouch()
                break
            case 1: {
                test.check(strip.groups.length === 2 && strip.visible, "two-drag-targets")
                test.sourceWindow = strip.groups[0][0]
                test.destination = strip.groups[1][0]
                test.current = strip.foreground[0]
                const first = strip.findCard(test.sourceWindow)
                const second = strip.findCard(test.destination)
                const plane = strip.testViewport
                const top = first.mapToItem(surface, first.width, first.height / 2)
                const bottom = second.mapToItem(surface, second.width, second.height / 2)
                test.check(root.sharedTilt && !root.flat && first.parent === plane && second.parent === plane &&
                           plane.transform[0].angle === 44 && Math.abs(first.testPile.transform[0].angle) < 0.1 &&
                           Math.abs(second.testPile.transform[0].angle) < 0.1 && bottom.y - top.y < strip.pitch - 2,
                           "cards-share-perspective")
                events.mousePress(surface, firstPoint.x, firstPoint.y, Qt.LeftButton, Qt.NoModifier, 0)
                events.mouseMove(surface, secondPoint.x, secondPoint.y, 5, Qt.LeftButton, Qt.NoModifier)
                break
            }
            case 2:
                test.check(strip.testViewport.transform[0].angle === 44, "plane-stays-aligned-during-drag")
                test.check(strip.mergeTarget === test.destination && strip.mergeProgress > 0 &&
                           test.destination.minimized, "hover-progress")
                events.mouseMove(surface, firstPoint.x, firstPoint.y, 5, Qt.LeftButton, Qt.NoModifier)
                break
            case 4:
                test.check(!strip.mergeTarget && test.destination.minimized && test.sourceWindow.minimized,
                           "leave-cancels-merge")
                events.mouseMove(surface, secondPoint.x, secondPoint.y, 5, Qt.LeftButton, Qt.NoModifier)
                break
            case 8:
                test.check(strip.foreground.includes(test.sourceWindow) && strip.foreground.includes(test.destination) &&
                           test.current.minimized && !strip.dragging, "preview-merge-before-release")
                events.mouseRelease(surface, secondPoint.x, secondPoint.y, Qt.LeftButton, Qt.NoModifier, 0)
                root.request(root.select, test.destination)
                break
            case 9:
                test.check(strip.foreground.length === 2 && test.current.minimized &&
                           test.sourceWindow.x + test.sourceWindow.width <= test.destination.x, "release-keeps-pair")
                {
                    const button = strip.testDetach
                    strip.revealByTouch()
                    events.mouseClick(surface, button.x + button.width / 2, button.y + button.height / 2,
                                      Qt.LeftButton, Qt.NoModifier, 0)
                }
                break
            case 10:
                test.check(test.destination.minimized && strip.foreground.length === 1 &&
                           strip.foreground[0] === test.sourceWindow, "detach-button-separates-active-window")
                root.edge = 2
                strip.revealByTouch()
                break
            case 11:
                test.touch = events.touchEvent(surface)
                test.touch.press(0, surface, firstPoint.x, firstPoint.y)
                test.touch.commit()
                test.touch.move(0, surface, secondPoint.x, secondPoint.y)
                test.touch.commit()
                break
            case 14:
                test.check(strip.foreground.includes(test.current) && strip.foreground.includes(test.destination) &&
                           test.sourceWindow.minimized, "top-edge-touch-merge")
                test.touch.release(0, surface, secondPoint.x, secondPoint.y)
                test.touch.commit()
                root.edge = 0
                break
            case 16:
                // Feed the drop controller from the same positions a title-bar move uses.
                root.movePoint = Qt.point(strip.x + firstPoint.x, strip.y + firstPoint.y)
                root.movingWindow = test.current
                break
            case 17:
                test.check(strip.dropTarget === test.sourceWindow, "title-bar-hover")
                break
            case 20:
                test.check(!test.current.minimized && test.sourceWindow.minimized, "hover-keeps-desktop-grab")
                root.finishMove(test.current, strip.output, root.movePoint, Qt.rect(-1, -1, 1, 1))
                break
            case 21:
                test.check(!root.movingWindow && strip.foreground.length === 2 &&
                           strip.foreground.includes(test.sourceWindow) && test.destination.minimized &&
                           test.current.x + test.current.width <= test.sourceWindow.x, "title-bar-drop-moves-only-one")
                root.movingWindow = test.current
                const button = strip.testDetach
                root.movePoint = Qt.point(strip.x + button.x + button.width / 2, strip.y + button.y + button.height / 2)
                break
            case 22:
                test.check(strip.overDetach(root.movePoint) && !strip.overNewStage(root.movePoint) &&
                           strip.testDetach.y < strip.testPark.y, "new-stage-target-at-edge")
                // KWin restores the pre-move coordinates when Escape cancels a move.
                root.finishMove(test.current, strip.output, root.movePoint, test.current.frameGeometry)
                break
            case 23:
                test.check(!strip.overNewStage(root.movePoint) && !test.current.minimized, "canceled-drop")
                root.movingWindow = test.current
                const current = test.geometry(test.current)
                test.originalGeometry = Qt.rect(current.x + 20, current.y + 20, current.width, current.height)
                root.finishMove(test.current, strip.output, root.movePoint, test.originalGeometry)
                break
            case 24:
                test.check(test.current.minimized && strip.foreground.length === 1 &&
                           strip.foreground[0] === test.sourceWindow &&
                           strip.groups.some(row => row.length === 1 && row[0] === test.current), "new-stage-is-separate")
                break
            case 25:
                strip.revealByTouch()
                break
            case 26: {
                const first = strip.findCard(strip.groups[0][0])
                const second = strip.findCard(strip.groups[1][0])
                const source = first.mapToItem(surface, 42, first.height / 2)
                const target = second.mapToItem(surface, 42, second.height / 2)
                events.mousePress(surface, source.x, source.y, Qt.LeftButton, Qt.NoModifier, 0)
                events.mouseMove(surface, target.x, target.y, 5, Qt.LeftButton, Qt.NoModifier)
                test.check(!!strip.mergeTarget, "preview-drag-target")
                events.mouseRelease(surface, target.x, target.y, Qt.LeftButton, Qt.NoModifier, 0)
                break
            }
            case 27:
                test.check(strip.foreground.length === 2 && test.sourceWindow.minimized, "preview-quick-drop")
                root.tileOnAdd = false
                strip.revealByTouch()
                break
            case 28: {
                const card = strip.findCard(test.sourceWindow)
                test.activeWindow = strip.foreground[0]
                test.activeGeometry = test.geometry(test.activeWindow)
                test.parkedGeometry = test.geometry(test.sourceWindow)
                const pair = card.testPair
                const point = pair.mapToItem(surface, pair.width / 2, pair.height / 2)
                events.mouseClick(surface, point.x, point.y, Qt.LeftButton, Qt.NoModifier, 0)
                break
            }
            case 29:
                test.check(strip.foreground.length === 3 && test.geometry(test.sourceWindow) === test.parkedGeometry &&
                           test.geometry(test.activeWindow) === test.activeGeometry, "plus-preserves-window-geometry")
                test.check(!root.detachedFrames.has(test.current) && !test.current.minimized,
                           "new-stage-window-reopens")
                timer.stop()
                test.active = false
                test.check(true, "unload")
            }
        }
    }
}
