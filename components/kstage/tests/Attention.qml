// SPDX-License-Identifier: MIT
import QtQuick
import org.kde.kwin as WM

Loader {
    id: test
    source: "Stage.qml"
    property int step: 0
    property var first
    property var requesting
    property var other
    property var overlay
    property real initialOpacity

    function check(ok, label) {
        if (!ok) {
            clock.stop()
            console.warn("STAGE-FAIL", label)
            throw Error(label)
        }
        console.warn("STAGE-PASS", label)
    }

    Timer {
        id: clock
        interval: 280
        repeat: true
        running: test.status === Loader.Ready
        onTriggered: {
            const root = test.item
            if (root.clients.length !== 3) return
            const strip = root.stripFor(WM.Workspace.screenOrder[0])
            if (!strip) return
            switch (test.step++) {
            case 0:
                [test.first, test.requesting, test.other] = root.clients
                root.request(root.select, test.first)
                break
            case 1:
                test.check(test.requesting.minimized && !root.attentionWindows.length, "attention-idle")
                test.requesting.demandsAttention = true
                break
            case 2:
                test.check(root.attentionWindows.length === 1 && root.attentionOwners[0] === test.requesting &&
                           test.requesting.minimized && strip.attentionPending && strip.wanted &&
                           WM.Workspace.activeWindow === test.first, "parked-attention-does-not-steal-focus")
                test.check(!root.testAttention.objectAt(0).visible, "parked-attention-has-no-desktop-outline")
                root.toggleOverview(strip.output)
                break
            case 3:
                test.check(root.overviewScreen && root.attentionWindows[0] === test.requesting,
                           "overview-retains-attention-target")
                root.closeOverview()
                root.request(root.select, test.requesting)
                break
            case 4:
                test.check(!test.requesting.demandsAttention && !root.attentionWindows.length && !strip.attentionPending,
                           "focusing-clears-attention")
                root.request(root.joinAndTile, test.first)
                break
            case 5:
                test.check(!test.requesting.minimized && !test.first.minimized, "visible-stage-for-attention")
                test.requesting.demandsAttention = true
                break
            case 6:
                test.overlay = root.testAttention.objectAt(0)
                test.check(test.overlay && test.overlay.visible && test.overlay.client === test.requesting &&
                           test.overlay.x === test.requesting.x && test.overlay.y === test.requesting.y &&
                           test.overlay.width === test.requesting.width, "outline-follows-window-frame")
                test.check(test.overlay.testPulse.accent.toString() === "#e73081", "outline-uses-custom-accent")
                test.initialOpacity = test.overlay.testPulse.opacity
                break
            case 7:
                test.check(test.overlay.testPulse.opacity !== test.initialOpacity, "accent-outline-pulses")
                test.requesting.frameGeometry = Qt.rect(test.requesting.x + 20, test.requesting.y + 12,
                                                        test.requesting.width - 30, test.requesting.height - 12)
                break
            case 8:
                test.check(test.overlay.x === test.requesting.x && test.overlay.y === test.requesting.y,
                           "outline-follows-moved-window")
                root.transitionMs = 0
                break
            case 9:
                test.check(test.overlay.visible && test.overlay.testPulse.opacity === 1, "reduced-motion-keeps-steady-outline")
                test.first.frameGeometry = Qt.rect(test.requesting.x, test.requesting.y, test.requesting.width, test.requesting.height)
                WM.Workspace.raiseWindow(test.first)
                break
            case 10:
                test.check(!test.overlay.visible, "covered-outline-does-not-draw-through-window")
                test.requesting.demandsAttention = false
                break
            case 11:
                test.check(!root.attentionWindows.length && root.testAttention.count === 0, "withdrawn-attention-removes-outline")
                test.requesting.demandsAttention = true
                root.toggle()
                break
            case 12:
                test.check(!root.attentionWindows.length && root.testAttention.count === 0, "pause-removes-attention")
                clock.stop()
                test.active = false
                test.check(true, "unload")
                break
            }
        }
    }
}
