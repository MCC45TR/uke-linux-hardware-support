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
    function check(condition, label) {
        if (!condition) {
            timer.stop()
            console.warn("STAGE-FAIL", label)
            throw new Error(label)
        }
        console.warn("STAGE-PASS", label)
    }
    Timer {
        id: timer
        interval: 210
        repeat: true
        running: test.status === Loader.Ready || test.step === 8
        onTriggered: {
            const root = test.item
            if (test.step === 0) {
                if (root.clients.length !== 3) return
                const windows = root.clients.slice()
                test.first = windows[0]
                test.second = windows[1]
                test.third = windows[2]
                root.request(root.select, test.third)
            } else if (test.step === 1) {
                test.check(test.first.minimized && test.second.minimized && !test.third.minimized, "single")
                root.request(root.join, test.first)
            } else if (test.step === 2) {
                test.check(!test.first.minimized && test.second.minimized && !test.third.minimized, "join")
                root.request(root.detach, test.first)
            } else if (test.step === 3) {
                test.check(test.first.minimized && test.second.minimized && !test.third.minimized, "detach")
                root.request(root.desktop, test.third)
            } else if (test.step === 4) {
                test.check(test.first.minimized && test.second.minimized && test.third.minimized, "desktop")
                root.request(root.next, null)
            } else if (test.step === 5) {
                test.check(!test.third.minimized, "return")
                root.toggle()
            } else if (test.step === 6) {
                test.check(!test.first.minimized && !test.second.minimized && !test.third.minimized, "restore")
                test.first.minimized = true
                root.toggle()
            } else if (test.step === 7) {
                test.check(test.first.minimized && test.second.minimized, "resume")
                test.active = false
            } else if (test.step === 8) {
                test.check(test.first.minimized && !test.second.minimized && !test.third.minimized, "unload")
                timer.stop()
            }
            ++test.step
        }
    }
}
