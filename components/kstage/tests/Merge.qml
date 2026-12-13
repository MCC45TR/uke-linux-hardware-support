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
    property int step: 0
    TestEvent { id: events }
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
            const y = strip.contentTop + 45
            const next = y + strip.pitch
            switch (test.step++) {
            case 0:
                strip.revealByTouch()
                break
            case 1:
                test.check(strip.groups.length === 2 && strip.visible, "two-drag-targets")
                test.sourceWindow = strip.groups[0][0]
                test.destination = strip.groups[1][0]
                test.current = strip.foreground[0]
                events.mousePress(surface, 42, y, Qt.LeftButton, Qt.NoModifier, 0)
                events.mouseMove(surface, 42, next, 5, Qt.LeftButton, Qt.NoModifier)
                break
            case 2:
                test.check(strip.mergeTarget === test.destination && strip.mergeProgress > 0 &&
                           test.destination.minimized, "hover-progress")
                events.mouseMove(surface, 42, y, 5, Qt.LeftButton, Qt.NoModifier)
                break
            case 4:
                test.check(!strip.mergeTarget && test.destination.minimized && test.sourceWindow.minimized,
                           "leave-cancels-merge")
                events.mouseMove(surface, 42, next, 5, Qt.LeftButton, Qt.NoModifier)
                break
            case 8:
                test.check(strip.foreground.includes(test.sourceWindow) && strip.foreground.includes(test.destination) &&
                           test.current.minimized && !strip.dragging, "preview-merge-before-release")
                events.mouseRelease(surface, 42, next, Qt.LeftButton, Qt.NoModifier, 0)
                break
            case 9:
                test.check(strip.foreground.length === 2 && test.current.minimized &&
                           test.sourceWindow.x + test.sourceWindow.width <= test.destination.x, "release-keeps-pair")
                root.request(root.detach, test.destination)
                root.edge = 2
                break
            case 10:
                strip.revealByTouch()
                break
            case 11:
                test.touch = events.touchEvent(surface)
                test.touch.press(0, surface, y, 42)
                test.touch.commit()
                test.touch.move(0, surface, next, 42)
                test.touch.commit()
                break
            case 14:
                test.check(strip.foreground.includes(test.current) && strip.foreground.includes(test.destination) &&
                           test.sourceWindow.minimized, "top-edge-touch-merge")
                test.touch.release(0, surface, next, 42)
                test.touch.commit()
                root.edge = 0
                break
            case 16:
                // Feed the same coordinates as an interactive title-bar move.
                root.moveOutput = strip.output
                root.movePoint = Qt.point(strip.x + 42, strip.y + y)
                root.movingWindow = test.current
                break
            case 17:
                test.check(strip.mergeTarget === test.sourceWindow, "title-bar-hover")
                break
            case 20:
                test.check(root.mergedWindow === test.current && strip.foreground.length === 2 &&
                           strip.foreground.includes(test.sourceWindow) && test.destination.minimized,
                           "title-bar-moves-only-one")
                root.finishMove(test.current, strip.output, root.movePoint, Qt.rect(-1, -1, 1, 1))
                break
            case 21:
                test.check(!root.mergedWindow && !root.movingWindow &&
                           test.current.x + test.current.width <= test.sourceWindow.x, "move-finish-tiles")
                timer.stop()
                test.active = false
                test.check(true, "unload")
            }
        }
    }
}
