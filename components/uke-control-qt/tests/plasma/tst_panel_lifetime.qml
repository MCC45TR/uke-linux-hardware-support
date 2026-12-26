// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import "../../src/plasma-applet/contents/ui" as Widget

TestCase {
    id: root
    name: "PanelLifetime"
    when: windowShown
    property int loads: 0
    Widget.PanelLoader {
        id: panel
        presented: false
        keepAlive: false
        sourceComponent: Item {
            Component.onCompleted: {
                ++root.loads
                panel.keepAlive = true
                panel.keepAlive = false
            }
        }
    }
    function test_lifetime() {
        panel.presented = true
        tryCompare(panel, "status", Loader.Ready)
        const initial = panel.item
        for (let i=0; i<12; ++i) {
            panel.keepAlive = true
            panel.presented = false
            wait(2)
            verify(panel.item === initial)
            panel.presented = true
            panel.keepAlive = false
            wait(2)
        }
        compare(loads, 1)
        panel.presented = false
        tryCompare(panel, "active", false)
        panel.presented = true
        tryCompare(panel, "status", Loader.Ready)
        compare(loads, 2)
    }
}
