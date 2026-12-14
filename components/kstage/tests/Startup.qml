// SPDX-License-Identifier: MIT
import QtQuick
import org.kde.kwin as WM

Loader {
    id: test
    source: "Stage.qml"
    property int step: 0

    function check(condition, label) {
        if (!condition) {
            timer.stop()
            console.warn("STAGE-FAIL", label)
            return false
        }
        console.warn("STAGE-PASS", label)
        return true
    }

    Timer {
        id: timer
        interval: 350
        repeat: true
        running: test.status === Loader.Ready
        onTriggered: {
            const root = test.item
            const strip = root.testStrips.objectAt(0)
            if (!strip || root.clients.length !== 4) return
            const settings = root.clients.find(w => root.isSettingsWindow(w))
            if (test.step === 0) {
                if (!test.check(settings && root.activationSettings === settings && !settings.minimized &&
                                WM.Workspace.activeWindow === settings, "settings-remains-visible")) return
                if (!test.check(!strip.foreground.length && strip.groups.length === 3 &&
                                strip.groups.every(row => row.length === 1 && row[0].minimized),
                                "existing-windows-start-in-separate-stages")) return
                root.toggle()
            } else if (test.step === 1) {
                if (!test.check(!root.running && root.clients.every(w => !w.minimized), "turning-off-restores-windows")) return
                root.toggle()
            } else if (test.step === 2) {
                if (!test.check(root.running && !root.activationSettings && strip.foreground.length === 1 &&
                                strip.groups.length === 3 && strip.groups.every(row => row.length === 1),
                                "turning-on-starts-separate-stages")) return
                root.request(root.join, strip.groups[0][0])
            } else if (test.step === 3) {
                if (!test.check(strip.foreground.length === 2, "startup-stages-can-be-joined")) return
                root.toggle()
                root.toggle()
            } else {
                if (!test.check(strip.foreground.length === 1 && strip.groups.length === 3 &&
                                strip.groups.every(row => row.length === 1), "restart-separates-previously-joined-windows")) return
                test.active = false
                console.warn("STAGE-PASS unload")
            }
            ++test.step
        }
    }
}
