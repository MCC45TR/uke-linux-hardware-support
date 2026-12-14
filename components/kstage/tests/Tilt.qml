// SPDX-License-Identifier: MIT
import QtQuick
import QtTest

Loader {
    id: test
    source: "Stage.qml"
    property int step: 0
    property double hoverAt: 0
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
                    if (angle !== 44 || card.testPile.transform[0].angle !== 0) return
                    console.warn("STAGE-PASS shared-tilt-default")
                    const point = card.mapToItem(surface, card.width / 2, card.height / 2)
                    events.mouseMove(surface, point.x, point.y, 0, Qt.NoButton, Qt.NoModifier)
                    test.hoverAt = Date.now()
                    return
                }
                if (Date.now() - test.hoverAt < 250 || !card.hot || angle !== 44 || card.parent !== next.parent ||
                        card.testPile.transform[0].angle !== 0 || next.testPile.transform[0].angle !== 0) return
                console.warn("STAGE-PASS shared-tilt-while-hovering")
                events.mouseMove(surface, 0, 0, 0, Qt.NoButton, Qt.NoModifier)
            } else if (test.step === 1) {
                if (!card || root.sharedTilt || angle !== 0 || card.testPile.transform[0].angle !== 44) return
                console.warn("STAGE-PASS individual-tilt-from-settings")
            } else if (test.step === 2) {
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
