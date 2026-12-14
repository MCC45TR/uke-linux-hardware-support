// SPDX-License-Identifier: MIT
import QtQuick
import org.kde.kwin as WM

Loader {
    id: test
    source: "Stage.qml"
    property int step: 0
    property var pair
    property var separate
    property var original
    property string home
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
        interval: 285
        repeat: true
        running: test.status === Loader.Ready
        onTriggered: {
            const root = test.item
            const screens = WM.Workspace.screenOrder
            if (!root || root.clients.length !== 3) return
            switch (test.step) {
            case 0:
                if (screens.length !== 2) return
                test.home = screens[1].name
                test.pair = root.clients.slice(0, 2)
                test.separate = root.clients[2]
                for (const w of root.clients) WM.Workspace.sendClientToScreen(w, screens[1])
                root.request(root.select, test.pair[0])
                break
            case 1:
                root.request(root.joinAndTile, test.pair[1])
                break
            case 2:
                test.check(root.stripFor(screens[1]).foreground.length === 2, "pair-before-switch")
                test.original = test.pair.map(w => w.frameGeometry)
                root.request(root.select, test.pair[0])
                break
            case 3:
                root.request(root.select, test.separate)
                break
            case 4:
                const row = root.stripFor(screens[1]).groups.find(row => row.includes(test.pair[0]))
                test.check(row.length === 2 && row[0] === test.pair[0], "last-active-window-in-card")
                root.request(root.select, row[0])
                break
            case 5:
                test.check(WM.Workspace.activeWindow === test.pair[0] &&
                           test.pair.every((w, i) => w.frameGeometry === test.original[i]),
                           "restore-last-focus-and-geometry")
                root.display = test.home
                root.schedule()
                test.check(true, "disable-secondary-now")
                break
            case 6:
                if (screens.length !== 1) return
                const fallback = root.stripFor(screens[0])
                if (!fallback || !fallback.foreground.length && !fallback.groups.length) return
                test.check(root.includesScreen(screens[0]), "fixed-connector-fallback")
                test.check([fallback.foreground, ...fallback.groups].some(row => test.pair.every(w => row.includes(w))),
                           "pair-on-remaining-output")
                test.check(true, "enable-secondary-now")
                break
            case 7:
                if (screens.length !== 2 || !test.pair.every(w => w.output?.name === test.home)) return
                const restored = root.stripFor(screens.find(output => output.name === test.home))
                if (!restored || !restored.foreground.length && !restored.groups.length) return
                test.check([restored.foreground, ...restored.groups].some(row => test.pair.every(w => row.includes(w))),
                           "pair-on-returning-output")
                test.check(true, "rotate-secondary-now")
                break
            case 8:
                const output = screens.find(o => o.name === test.home)
                if (output.geometry.height <= output.geometry.width) return
                test.check(root.stripFor(output).area.height > root.stripFor(output).area.width, "rail-fits-rotation")
                root.display = "all"
                root.returnToDisplay = false
                root.schedule()
                test.check(true, "disable-without-return-now")
                break
            case 9:
                if (screens.length !== 1 || !test.pair.every(w => w.output === screens[0])) return
                test.check(true, "enable-without-return-now")
                break
            case 10: {
                if (screens.length !== 2 || root.outputNames.length !== 2 || root.migratingGroups.length) return
                const screen = screens.find(o => o.name !== test.home)
                const fallback = root.stripFor(screen)
                test.check(test.pair.every(w => w.output === screen) &&
                           [fallback.foreground, ...fallback.groups].some(row => test.pair.every(w => row.includes(w))),
                           "keep-pair-on-fallback-when-return-disabled")
                test.check(true, "slow-motion-now")
                break
            }
            case 11:
                if (root.effectiveDuration === root.transitionMs) return
                test.check(root.effectiveDuration === root.transitionMs * 2, "plasma-motion-factor")
                root.followPlasmaMotion = false
                test.check(root.effectiveDuration === root.transitionMs, "custom-duration")
                test.check(true, "disable-motion-now")
                break
            case 12:
                if (root.effectiveDuration !== 0) return
                test.check(root.effectiveDuration === 0, "system-reduced-motion")
                timer.stop()
                test.active = false
                test.check(true, "unload")
                break
            }
            ++test.step
        }
    }
}
