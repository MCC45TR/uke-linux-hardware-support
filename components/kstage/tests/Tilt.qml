// SPDX-License-Identifier: MIT
import QtQuick
import QtTest

Loader {
    id: test
    source: "Stage.qml"
    property int step: 0
    property double hoverAt: 0
    property point neighbourBefore
    property var touch
    property point touchPoint
    TestEvent { id: events }

    Timer {
        interval: 100
        repeat: true
        running: test.status === Loader.Ready
        onTriggered: {
            const root = test.item
            const strip = root.testStrips.objectAt(0)
            if (!strip || root.clients.length !== 3 || strip.groups.length !== 2) return
            const angle = strip.testViewport.transform[0].angle
            const card = strip.findCard(strip.groups[0][0])
            if (test.step === 0) {
                if (!strip.wanted) strip.revealByTouch()
                const next = strip.findCard(strip.groups[1][0])
                if (!card || !next || !root.sharedTilt || strip.testShelf.opacity < 1) return
                const surface = strip.contentItem
                if (!test.hoverAt) {
                    if (angle !== 44 || card.testPile.transform[0].angle !== 0 ||
                        card.perspective !== 1 || next.perspective !== 1 || strip.flying.length ||
                        Math.abs(next.position + next.inset - card.position - card.inset - card.span - strip.spacing) > 0.01) return
                    test.neighbourBefore = next.testPile.mapToItem(surface, next.width, 0)
                    const near = card.testPile.mapToItem(surface, 0, 0)
                    const far = card.testPile.mapToItem(surface, card.width, 0)
                    if (Math.abs(near.y - far.y) < 1) throw new Error("The shared plane does not converge")
                    const tall = { width: 300, height: 800 }
                    const wide = { width: 1000, height: 400 }
                    const slots = strip.layoutRows([[tall], [wide]])
                    if (slots[0].span <= slots[1].span ||
                        slots[1].offset - slots[0].span !== strip.spacing)
                        throw new Error("Preview spacing must follow the occupied space in each row")
                    const plus = card.testPair
                    const anchor = plus.mapToItem(surface, 0, 0)
                    const corner = plus.mapToItem(surface, plus.width, 0)
                    if (!plus.visible || Math.abs(anchor.y - corner.y) > 0.01 ||
                        Math.abs(corner.x - anchor.x - plus.width) > 0.01)
                        throw new Error("The add button must keep its screen-space shape")
                    root.showAddButton = false
                    if (plus.visible) throw new Error("The add button cannot be hidden")
                    root.showAddButton = true
                    console.warn("STAGE-PASS shared-tilt-default")
                    const point = card.mapToItem(surface, card.width / 2, card.inset + card.span / 2)
                    events.mouseMove(surface, point.x, point.y, 0, Qt.NoButton, Qt.NoModifier)
                    test.hoverAt = Date.now()
                    return
                }
                if (Date.now() - test.hoverAt < 250 || !card.hot || angle !== 44 || card.parent !== next.parent ||
                        card.testPile.straighten !== 1 || next.testPile.straighten !== 0) return
                const near = card.testPile.mapToItem(surface, 0, 0)
                const far = card.testPile.mapToItem(surface, card.width, 0)
                const neighbourAfter = next.testPile.mapToItem(surface, next.width, 0)
                if (Math.abs(near.y - far.y) > 1 || Math.abs(neighbourAfter.x - test.neighbourBefore.x) > 0.01 ||
                        Math.abs(neighbourAfter.y - test.neighbourBefore.y) > 0.01) {
                    test.active = false
                    throw new Error("Hover moved the wrong plane: " + near + " " + far + " " +
                                    test.neighbourBefore + " " + neighbourAfter)
                }
                console.warn("STAGE-PASS shared-tilt-while-hovering")
                events.mouseMove(surface, 0, 0, 0, Qt.NoButton, Qt.NoModifier)
            } else if (test.step === 1) {
                if (card.hot || card.testPile.straighten > 0) return
                const surface = strip.contentItem
                test.touchPoint = card.mapToItem(surface, card.width / 2, card.inset + card.span / 2)
                test.touch = events.touchEvent(surface)
                test.touch.press(0, surface, test.touchPoint.x, test.touchPoint.y)
                test.touch.commit()
            } else if (test.step === 2) {
                const next = strip.findCard(strip.groups[1][0])
                if (!card.hot || card.testPile.straighten !== 1 || next.hot || next.testPile.straighten !== 0) return
                console.warn("STAGE-PASS touch-straightens-one-card")
                test.touch.release(0, strip.contentItem, 0, test.touchPoint.y)
                test.touch.commit()
            } else if (test.step === 3) {
                if (!card || root.sharedTilt || angle !== 0 || card.testPile.transform[0].angle !== 44) return
                console.warn("STAGE-PASS individual-tilt-from-settings")
            } else if (test.step === 4) {
                if (!card || !root.sharedTilt || angle !== 44 || card.testPile.transform[0].angle !== 0) return
                console.warn("STAGE-PASS shared-tilt-from-settings")
                root.recent = false
                strip.revealed = false
            } else {
                if (strip.visible || strip.testCards.count) return
                console.warn("STAGE-PASS hidden-strip-releases-cards")
                test.active = false
                console.warn("STAGE-PASS unload")
            }
            ++test.step
        }
    }
}
