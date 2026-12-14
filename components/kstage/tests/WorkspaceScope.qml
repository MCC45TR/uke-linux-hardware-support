// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import org.kde.kwin as WM

Loader {
    id: test
    source: "Stage.qml"
    property var first
    property var other
    property var home: null
    property int step: 0
    TestEvent { id: events }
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
        interval: 260
        repeat: true
        running: test.status === Loader.Ready
        onTriggered: {
            const root = test.item
            const strip = root?.testStrips.objectAt(0)
            if (!strip || root.clients.length !== 3) return
            switch (test.step++) {
            case 0:
                test.check(root.limitDesktops && root.limitActivities && !root.openTextDrops, "scope-defaults")
                test.home = WM.Workspace.currentDesktop
                test.first = strip.groups[0][0]
                test.other = strip.foreground[0]
                WM.Workspace.createDesktop(1, "Other")
                test.other.desktops = [WM.Workspace.desktops[1]]
                root.request(root.select, test.first)
                break
            case 1:
                test.check(!strip.foreground.includes(test.other) && !strip.groups.some(row => row.includes(test.other)),
                           "current-desktop-only")
                root.limitDesktops = false
                root.schedule()
                break
            case 2:
                test.check(strip.groups.some(row => row.includes(test.other)), "all-desktops")
                root.request(root.select, test.other)
                break
            case 3:
                test.check(WM.Workspace.currentDesktop !== test.home && WM.Workspace.activeWindow === test.other,
                           "cross-desktop-activation")
                test.check(!root.inScope({ desktops: [test.home], activities: ["other"] }, test.home, "current"),
                           "current-activity-only")
                root.limitActivities = false
                test.check(root.inScope({ desktops: [test.home], activities: ["other"] }, test.home, "current"),
                           "all-activities")
                strip.revealByTouch()
                break
            case 4: {
                const card = strip.findCard(test.first)
                const badge = card?.testBadges.children[0]
                test.check(!!badge && badge.width > 5, "app-badge-available")
                const center = badge.mapToItem(strip.contentItem, badge.width / 2, badge.height / 2)
                events.mouseClick(strip.contentItem, center.x, center.y, Qt.LeftButton, Qt.NoModifier, 0)
                break
            }
            case 5:
                test.check(root.overviewApp === root.appKey(test.first), "app-badge-opens-picker")
                test.check(root.overviewSections.every(section => section.rows.every(row =>
                    row.every(w => root.appKey(w) === root.overviewApp))), "app-picker-filters")
                root.activateOverview(test.first)
                break
            case 6:
                test.check(!root.overviewScreen && WM.Workspace.activeWindow === test.first, "app-picker-activation")
                timer.stop()
                test.active = false
                test.check(true, "unload")
                break
            }
        }
    }
}
