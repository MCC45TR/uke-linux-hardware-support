// SPDX-License-Identifier: MIT
import QtQuick
import org.kde.kwin as WM

Loader {
    id: test
    source: "Stage.qml"
    property int step: 0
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
        interval: 400
        repeat: true
        running: test.status === Loader.Ready
        onTriggered: {
            const root = test.item
            if (root.clients.length !== 3 || root.testStrips.count !== 2) return
            const a = root.testStrips.objectAt(0)
            const b = root.testStrips.objectAt(1)
            const first = WM.Workspace.screenOrder[0]
            const second = WM.Workspace.screenOrder[1]
            const target = a.output === first ? a : b
            const other = target === a ? b : a
            function choose(name) {
                root.display = name
                root.schedule()
            }
            switch (test.step++) {
            case 0:
                test.check(first !== second && root.includesScreen(first) && root.includesScreen(second), "all-outputs")
                for (const w of root.clients) WM.Workspace.sendClientToScreen(w, first)
                break
            case 1:
                choose("primary")
                root.request(root.select, root.clients[0])
                break
            case 2:
                test.check(target.available && !other.available && root.includesScreen(first) &&
                           !root.includesScreen(second), "primary-only")
                choose(second.name)
                break
            case 3:
                test.check(!target.available && root.clients.every(w => !w.minimized), "restore-excluded")
                for (const w of root.clients) WM.Workspace.sendClientToScreen(w, second)
                break
            case 4:
                root.request(root.select, root.clients[0])
                break
            case 5:
                test.check(!target.available && other.available && root.clients.filter(w => w.minimized).length === 2,
                           "named-connector")
                choose("unplugged-test-output")
                break
            case 6:
                test.check(!a.available && !b.available && root.clients.every(w => !w.minimized), "disconnected")
                choose("all")
                break
            case 7:
                test.check(other.available && root.includesScreen(first), "restore-all")
                timer.stop()
                console.warn("STAGE-PASS unload")
                test.active = false
            }
        }
    }
}
