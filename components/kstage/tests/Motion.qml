// SPDX-License-Identifier: MIT
import QtQuick

Loader {
    id: test
    source: "Stage.qml"
    property int step: 0
    property var window
    property int parkFrames: 0
    property int restoreFrames: 0
    property bool curved: false
    property bool continuousTilt: false

    function check(ok, name) {
        if (!ok) {
            timer.stop()
            console.warn("STAGE-FAIL", name)
            throw new Error(name)
        }
        console.warn("STAGE-PASS", name)
    }

    Timer {
        interval: 16
        repeat: true
        running: test.status === Loader.Ready && test.step >= 5
        onTriggered: {
            const strip = test.item.testStrips.objectAt(0)
            const flight = strip?.flights.get(test.window)
            if (!flight || flight.progress <= 0.05 || flight.progress >= 0.95) return
            if (flight.parking) test.parkFrames++
            else test.restoreFrames++
            const t = flight.progress
            const edge = flight.corners[0]
            const linearX = flight.from[0].x * (1 - t) + flight.to[0].x * t
            const linearY = flight.from[0].y * (1 - t) + flight.to[0].y * t
            if (Math.hypot(edge.x - linearX, edge.y - linearY) > 1) test.curved = true
            const top = flight.corners[1].y - flight.corners[0].y
            const bottom = flight.corners[2].y - flight.corners[3].y
            if (Math.abs(top - bottom) > 0.1) test.continuousTilt = true
        }
    }

    Timer {
        id: timer
        repeat: true
        interval: 390
        running: test.status === Loader.Ready
        onTriggered: {
            const root = test.item
            const strip = root.testStrips.objectAt(0)
            if (!strip || root.clients.length !== 3) return
            switch (test.step++) {
            case 0:
                test.window = root.clients[0]
                root.recent = false
                root.request(root.select, test.window)
                break
            case 1:
                test.check(!strip.visible && !test.window.minimized, "hidden-strip-before-flight")
                strip.ukeStageMillis = 0
                root.request(root.detach, test.window, test.window)
                break
            case 2:
                test.check(test.window.minimized && strip.flightAccepted && strip.ukeStageMillis >= 100 &&
                           strip.ukeStageWidth > 1 && strip.ukeStageHeight > 1, "hidden-strip-minimize-animates-to-card")
                strip.ukeStageMillis = 0
                root.request(root.select, test.window)
                break
            case 3:
                test.check(!test.window.minimized && strip.flightAccepted && strip.ukeStageMillis >= 100,
                           "hidden-strip-restore-animates-from-card")
                strip.revealByTouch()
                break
            case 4:
                root.cornerRadius = 8
                root.request(root.detach, test.window, test.window)
                break
            case 5:
                test.check(test.window.minimized && test.parkFrames >= 2 && test.curved && test.continuousTilt,
                           "curved-projected-parking")
                test.curved = false
                test.continuousTilt = false
                root.request(root.select, test.window)
                break
            case 6:
                test.check(!test.window.minimized && test.restoreFrames >= 2 && test.curved && test.continuousTilt &&
                           strip.flying.length === 0, "curved-unfolding-restore")
                timer.stop()
                test.active = false
                test.check(true, "unload")
            }
        }
    }
}
