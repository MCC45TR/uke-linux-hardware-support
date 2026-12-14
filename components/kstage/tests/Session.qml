// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import org.kde.kwin as WM

Loader {
    id: test
    source: "Stage.qml"
    property int step: 0
    property var first
    property var second
    property var third
    property var chosen
    property rect released
    property bool menuClicked: false
    QtObject {
        id: popup
        property bool appletPopup: true
        property bool onAllDesktops: true
        property var activities: []
        property bool hidden: false
        property bool minimized: false
        property bool deleted: false
        property int x: 0
        property int y: 0
        property int width: 420
        property int height: 640
    }
    TestEvent { id: events }
    function tap(surface, x, y) {
        const touch = events.touchEvent(surface)
        touch.press(0, surface, x, y)
        touch.commit()
        touch.release(0, surface, x, y)
        touch.commit()
    }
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
        interval: 300
        repeat: true
        running: test.status === Loader.Ready || test.step === 35
        onTriggered: {
            const root = test.item
            const strip = root ? root.testStrips.objectAt(0) : null
            const surface = strip ? strip.contentItem : null
            if (test.step === 0) {
                if (root.clients.length !== 3) return
                const windows = root.clients.slice()
                test.first = windows[0]
                test.second = windows[1]
                test.third = windows[2]
                root.request(root.select, test.third)
            } else if (test.step === 1) {
                // A client may initially cover the rail while its window geometry settles.
                if (!strip.wanted) strip.revealByTouch()
                if (strip.testShelf.opacity < 1 || !strip.findCard(strip.groups[0]?.[0])) return
                test.check(test.first.minimized && test.second.minimized && !test.third.minimized, "single")
                test.check(!root.flat && root.rememberOrder && root.maxGroups === 4 && root.previewScale === 120 &&
                           root.spacing === 18 && root.tilt === 44 &&
                           strip.ukeStageDuration === 210, "preferences")
                test.chosen = strip.groups[0][0]
                events.mousePress(surface, 35, strip.contentTop + 45, Qt.LeftButton, Qt.NoModifier, 0)
                events.mouseMove(surface, 175, strip.contentTop + 45, 5, Qt.LeftButton, Qt.NoModifier)
                events.mouseMove(surface, 40, strip.contentTop + 45, 5, Qt.LeftButton, Qt.NoModifier)
                events.mouseRelease(surface, 40, strip.contentTop + 45, Qt.LeftButton, Qt.NoModifier, 0)
                test.check(strip.lifted && !strip.handingOff, "cancel-glides-home")
            } else if (test.step === 2) {
                test.check(!strip.lifted && test.chosen.minimized && !test.third.minimized, "cancel-drag")
                for (let i = 0; i < strip.testCards.count; ++i) {
                    const card = strip.testCards.itemAt(i)
                    if (card.present && card.slot === 0)
                        test.check(card.testPile.straighten > 0.99 && card.testPile.transform[0].angle < 1, "hover-parallel")
                }
                const expanded = strip.findCard(test.chosen)
                const left = expanded.bounds(expanded.members[0])
                const right = expanded.bounds(expanded.members[1])
                test.check(expanded.testPile.spread > 0.99 && left.x + left.width < right.x, "hover-side-by-side")
                const tall = {width: 300, height: 720}
                const wide = {width: 980, height: 350}
                const fan = strip.fanLayout([tall, wide, tall])
                const first = strip.thumbnail(tall, 0, 3)
                const gap = fan[1].x - fan[0].x - fan[0].width
                test.check(Math.abs(fan[0].x - first.x) < 0.01 && gap >= 4 && gap <= 12 &&
                           Math.abs(fan[2].x - fan[1].x - fan[1].width - gap) < 0.01 &&
                           fan[1].width > fan[0].width, "fan-uses-window-widths-and-fixed-edge")
                root.showIcons = false
                test.check(!expanded.testBadges.visible, "icons-off")
                root.showIcons = true
                test.check(expanded.testBadges.visible, "icons-on")
                events.mouseClick(surface, 40, strip.contentTop + 45, Qt.RightButton, Qt.NoModifier, 0)
                test.check(strip.testMenu.visible && test.chosen.minimized, "right-click-menu")
            } else if (test.step === 3) {
                if (!test.menuClicked) {
                    test.check(strip.testMenu.visible, "menu-after-layout")
                    events.mouseClick(strip.testMenu.contentItem, 80, 40 + (strip.tablet ? 58 : 46) * 2.5,
                                      Qt.LeftButton, Qt.NoModifier, 0)
                    test.menuClicked = true
                    return
                }
                test.check(!test.chosen.minimized && !test.third.minimized, "menu-join")
                root.request(root.detach, test.chosen)
            } else if (test.step === 4) {
                if (!strip.wanted) strip.revealByTouch()
                const card = strip.findCard(strip.groups[0]?.[0])
                if (strip.testShelf.opacity < 1 || !card || !card.visible) return
                test.check(test.first.minimized && test.second.minimized && !test.third.minimized, "detach")
                const grab = card.mapToItem(surface, 35, 45)
                events.mousePress(surface, grab.x, grab.y, Qt.LeftButton, Qt.NoModifier, 0)
                events.mouseMove(surface, 175, grab.y, 5, Qt.LeftButton, Qt.NoModifier)
            } else if (test.step === 5) {
                test.released = strip.liftRect
                test.check(strip.lifted && strip.liftReady && strip.accepting && test.released.width > strip.liftOrigin.width &&
                           test.released.x > strip.liftOrigin.x, "drag-follows-grab")
                events.mouseRelease(surface, 180, strip.contentTop + 45, Qt.LeftButton, Qt.NoModifier, 0)
            } else if (test.step === 6) {
                test.check(!test.chosen.minimized && !test.third.minimized, "drag-join")
                test.check(!strip.lifted && strip.ukeStageMillis > 0 &&
                           Math.abs(strip.ukeStageX - strip.x - test.released.x - test.released.width / 2) < 1 &&
                           Math.abs(strip.ukeStageY - strip.y - test.released.y - test.released.height / 2) < 1,
                           "drag-release-origin")
                root.request(root.detach, test.chosen)
            } else if (test.step === 7) {
                test.third.setMaximize(true, true)
                reveal.start()
            } else if (test.step === 8) {
                if (strip.wanted && strip.testShelf.opacity < 1) return
                test.check(test.third.maximizeMode && strip.visible, "reveal-maximized")
                const chosen = strip.groups[0][0]
                const card = strip.findCard(chosen)
                if (!card || !card.visible) return
                test.chosen = chosen
                const pair = card.testPair
                root.centerAddButton = true
                test.check(Math.abs(pair.y + pair.height / 2 - pair.anchor.y) < 1 &&
                           Math.abs(pair.anchor.y - strip.projectPoint(card.x + card.width - pair.width / 2,
                                                                     card.y + card.height / 2).y) < 1,
                           "centered-add-button")
                const point = pair.mapToItem(surface, pair.width / 2, pair.height / 2)
                test.tap(surface, point.x, point.y)
            } else if (test.step === 9) {
                root.centerAddButton = false
                test.check(!test.chosen.minimized && !test.third.minimized && !test.third.maximizeMode &&
                           test.third.x + test.third.width <= test.chosen.x &&
                           test.chosen.x + test.chosen.width <= strip.area.x + strip.area.width, "touch-plus-side-by-side")
                root.request(root.select, strip.groups[0][0])
            } else if (test.step === 10) {
                test.check(test.third.minimized && test.chosen.minimized && strip.groups[0].length === 2, "park-pair")
                root.request(root.select, strip.groups[0][0])
            } else if (test.step === 11) {
                test.check(!test.third.minimized && !test.chosen.minimized &&
                           test.third.x + test.third.width <= test.chosen.x, "return-pair")
                test.check(strip.footer > 0, "group-button")
                test.tap(surface, 40, strip.contentTop + strip.contentHeight - 22)
            } else if (test.step === 12) {
                test.check(test.first.minimized && test.second.minimized && test.third.minimized, "desktop")
                root.request(root.next, null)
            } else if (test.step === 13) {
                test.check(!test.third.minimized, "return")
                root.toggle()
            } else if (test.step === 14) {
                test.check(!test.first.minimized && !test.second.minimized && !test.third.minimized, "restore")
                test.first.minimized = true
                root.toggle()
            } else if (test.step === 15) {
                test.check(test.first.minimized && test.second.minimized, "resume")
                test.check(root.popup(popup), "applet-popup")
                root.popups = [popup]
                test.check(strip.blocked && !strip.wanted, "popup-overlap")
                popup.x = 760
                test.check(!strip.blocked && strip.wanted, "popup-outside")
                root.popups = []
                const y = strip.y + strip.contentTop + 40
                const old = Qt.rect(-1,-1,1,1)
                root.movePoint = Qt.point(strip.x + 1, y)
                root.movingWindow = test.third
                root.finishMove(test.third, strip.output, Qt.point(strip.x + 1, y), old)
                test.check(!root.command && !strip.cardAt(Qt.point(strip.x + 50,
                    strip.y + strip.contentTop + strip.cardHeight + 1)), "edge-and-gap-pass-through")
                root.movePoint = Qt.point(strip.x + 45, y)
                root.movingWindow = test.third
                root.finishMove(test.third, strip.output, Qt.point(strip.x + 45, y), old)
                test.check(root.command === root.dropWindow && root.pending === test.second, "window-to-card")
            } else if (test.step === 16) {
                test.check(strip.count === 0 && strip.foreground.length === 2 && strip.footer > 0 &&
                           strip.wanted && !strip.covered, "last-pair-button")
                events.mouseClick(surface, 40, strip.contentTop + strip.contentHeight - 22, Qt.LeftButton, Qt.NoModifier, 0)
            } else if (test.step === 17) {
                test.check(strip.count === 1 && strip.groups[0].length === 2 &&
                           test.second.minimized && test.third.minimized, "park-last-pair")
                root.edge = 1
            } else if (test.step >= 18 && test.step <= 21) {
                const e = root.edge
                const portrait = strip.thumbnail({width:300, height:900}, 0, 1, 0)
                const wide = strip.thumbnail({width:900, height:300}, 0, 1, 0)
                function gap(r) {
                    return [r.x, strip.cardWidth - r.x - r.width, r.y,
                            strip.cardHeight - r.y - r.height][e]
                }
                test.check(Math.abs(gap(portrait) - 5) < 0.01 && Math.abs(gap(wide) - 5) < 0.01,
                           "edge-gap-" + e)
                const box = strip.cell(22, strip.contentTop + 35, 1, 1)
                const pt = Qt.point(strip.x + box.x, strip.y + box.y)
                test.check(!!strip.cardAt(pt), "edge-hit-" + e)
                if (test.step === 21) {
                    root.edge = 2
                    root.request(root.select, test.second)
                } else root.edge = (e + 1) % 4
            } else if (test.step === 22) {
                const screen = strip.output
                const rect = screen.geometry
                const topPanel = { output: screen, frameGeometry: Qt.rect(rect.x + 30, rect.y + 9, 300, 34) }
                const sidePanel = { output: screen, frameGeometry: Qt.rect(rect.x + 10, rect.y + 70, 40, 260) }
                const area = root.railArea(screen, Qt.rect(rect.x, rect.y, rect.width, rect.height), [topPanel, sidePanel])
                test.check(area.x === rect.x + 50 && area.y === rect.y + 43 &&
                           area.width === rect.width - 50 && area.height === rect.height - 43,
                           "rail-respects-floating-panel-offsets")
                topPanel.frameGeometry = Qt.rect(rect.x + 30, rect.y + 9, 300, 48)
                sidePanel.hidden = true
                const afterMove = root.railArea(screen, Qt.rect(rect.x, rect.y, rect.width, rect.height),
                                                [topPanel, sidePanel])
                test.check(afterMove.x === rect.x && afterMove.y === rect.y + 57,
                           "rail-tracks-resized-and-hidden-panels")
                test.check(strip.footer > 0 && strip.testParkLabel.rotation === 0 &&
                           strip.testPark.x > strip.contentTop + strip.cardSpan,
                           "top-edge-footer-reads-left-to-right")
                strip.groups = [[test.second]]
                strip.area = Qt.rect(area.x, area.y, 148, 90)
                root.spacing = 64
                test.check(strip.x >= area.x && strip.y >= area.y &&
                           strip.width <= 148 && strip.height <= 90 &&
                           strip.count > 0 && strip.contentHeight <= strip.surfaceLength,
                           "rail-fits-short-work-area")
                root.edge = 0
                root.edgeAlignment = 0
                root.schedule()
            } else if (test.step === 23) {
                const start = strip.horizontal ? strip.x : strip.y
                const base = strip.horizontal ? strip.area.x : strip.area.y
                test.check(Math.abs(start + strip.contentTop - base -
                           (strip.length - strip.contentHeight) * root.edgeAlignment / 2) <= 1,
                           "edge-alignment-" + root.edge + "-" + root.edgeAlignment)
                if (root.edgeAlignment < 2) {
                    ++root.edgeAlignment
                    --test.step
                } else if (root.edge < 3) {
                    root.edgeAlignment = 0
                    ++root.edge
                    --test.step
                } else {
                    test.step = 34
                    test.active = false
                }
            } else if (test.step === 35) {
                test.check(test.first.minimized && !test.second.minimized && !test.third.minimized, "unload")
                timer.stop()
            }
            ++test.step
        }
    }
    Timer {
        id: reveal
        interval: 110
        onTriggered: {
            test.check(test.item.testEdge.enabled, "touch-edge-enabled")
            test.item.testEdge.activated()
        }
    }
}
