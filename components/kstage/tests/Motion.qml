// SPDX-License-Identifier: MIT
import QtQuick

Loader {
    id: test
    source: "Stage.qml"
    property int step: 0
    property var window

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
                timer.stop()
                test.active = false
                test.check(true, "unload")
            }
        }
    }
}
