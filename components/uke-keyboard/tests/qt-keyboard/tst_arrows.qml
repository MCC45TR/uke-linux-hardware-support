import QtQuick
import "../../qml" as Uke
import QtTest

Item {
    width: 800; height: 350
    QtObject {
        id: input
        property var keys: []
        function desktopKey(code, pressed) { keys = keys.concat([[code, pressed]]) }
        function cancelDesktopTouch() {}
    }
    Uke.DesktopDeck {
        id: deck
        anchors.fill: parent
        keycaps: []
        nativePanel: input
    }
    TestCase {
        name: "PCArrows"
        when: windowShown
        function test_fn_media_and_super() {
            input.keys = []
            const fn = findChild(deck, "pc-fn")
            const tux = findChild(deck, "pc-key-125")
            verify(tux.symbol.toString().endsWith("/super.svg"))
            fn.setHeld(true)
            fn.setHeld(false)
            verify(fn.latched)
            const mapped = [113,114,115,248,224,225,165,164,163,166,99,140]
            for (let i = 0; i < 12; ++i) {
                const key = findChild(deck, "pc-key-" + deck.functionKeys[i+1][0])
                verify(key.symbol.toString().endsWith(".svg"))
                key.setHeld(true)
                if (i === 11) {
                    fn.setHeld(true)
                    fn.setHeld(false)
                    verify(!fn.latched)
                }
                key.setHeld(false)
                compare(input.keys.slice(-2), [[mapped[i],true],[mapped[i],false]])
            }
            const key = findChild(deck, "pc-key-59")
            key.setHeld(true)
            key.setHeld(false)
            compare(input.keys.slice(-2), [[59,true],[59,false]])
            input.keys = []
        }
        function test_static_touch_ratios() {
            deck.touchLayout = true
            const pad = findChild(deck, "pc-touchpad")
            for (const fraction of [0.4, 0.5, 0.6, 0.7]) {
                deck.keyboardFraction = fraction
                wait(70)
                const divider = findChild(deck, "pc-divider")
                compare(divider.height, 20)
                const usable = deck.height - divider.height
                compare(deck.keyboardHost.height, Math.round(usable * fraction))
                compare(deck.keyboardHost.height + findChild(deck, "pc-touchpad-area").height, usable)
                verify(pad.visible)
                verify(!findChild(deck,"pc-key-14").visible)
            }
            deck.touchLayout = false
            deck.keyboardFraction = 0
        }
        function test_rows_icons_and_input() {
            const left = findChild(deck, "pc-key-105")
            const up = findChild(deck, "pc-key-103")
            const down = findChild(deck, "pc-key-108")
            const right = findChild(deck, "pc-key-106")
            verify(left && up && down && right)
            const pos = key => key.mapToItem(deck, 0, 0)
            compare(pos(left).y, pos(up).y)
            compare(pos(up).x, pos(down).x)
            compare(pos(left).y, pos(right).y)
            verify(Math.abs(pos(down).y + down.height - (pos(left).y + left.height)) <= 1)
            verify(up.height < left.height && down.height < left.height)
            verify(left.symbol.toString().endsWith("/arrow-left.svg"))
            verify(findChild(deck, "pc-key-14").symbol.toString().endsWith("/backspace.svg"))
            const inputSequence = touchEvent(deck)
            for (const key of [up, down]) {
                inputSequence.press(0, key, key.width / 2, key.height / 2).commit()
                inputSequence.release(0, key, key.width / 2, key.height / 2).commit()
                wait(100)
            }
            compare(input.keys, [[103,true],[103,false],[108,true],[108,false]])
        }
    }
}
