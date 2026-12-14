// SPDX-License-Identifier: MIT
import QtQuick
import org.kde.kwin as WM

Loader {
    id: test
    source: "Stage.qml"
    property int step: 0
    property var first
    property var pinned
    property var other
    property rect frame
    function check(ok, label) {
        if (!ok) {
            timer.stop()
            console.warn("STAGE-FAIL", label)
            throw Error(label)
        }
        console.warn("STAGE-PASS", label)
    }
    Timer {
        id: timer
        interval: 280
        repeat: true
        running: test.status === Loader.Ready
        onTriggered: {
            const root = test.item
            const strip = root.stripFor(WM.Workspace.screenOrder[0])
            if (!strip || root.clients.length !== 3) return
            switch (test.step++) {
            case 0:
                [test.first, test.pinned, test.other] = root.clients
                root.request(root.select, test.first)
                break
            case 1:
                root.request(root.joinAndTile, test.pinned)
                break
            case 2:
                test.check(strip.foreground.includes(test.first) && strip.foreground.includes(test.pinned),
                           "pin-starts-in-a-group")
                test.frame = Qt.rect(test.pinned.x, test.pinned.y, test.pinned.width, test.pinned.height)
                root.togglePin(test.pinned)
                root.request(root.select, test.other)
                break
            case 3:
                test.check(root.isPinned(test.pinned) && test.pinned.keepAbove && !test.pinned.minimized &&
                           strip.foreground.includes(test.other) && test.first.minimized,
                           "pin-survives-stage-switch")
                test.check(test.frame === Qt.rect(test.pinned.x, test.pinned.y, test.pinned.width, test.pinned.height),
                           "pin-preserves-frame")
                WM.Workspace.activeWindow = test.pinned
                break
            case 4:
                test.check(strip.foreground.includes(test.other), "pin-focus-does-not-switch-stage")
                root.togglePin(test.pinned)
                break
            case 5:
                test.check(!root.isPinned(test.pinned) && !test.pinned.keepAbove &&
                           strip.groups.some(row => row.includes(test.pinned) && row.includes(test.first)),
                           "unpin-returns-to-original-stage")
                root.togglePin(test.pinned)
                root.toggle()
                break
            case 6:
                test.check(!test.pinned.keepAbove && !root.pinnedWindows.length &&
                           [test.first, test.pinned, test.other].every(w => !w.minimized),
                           "pause-releases-pin-and-parked-windows")
                timer.stop()
                test.active = false
                test.check(true, "unload")
                break
            }
        }
    }
}
