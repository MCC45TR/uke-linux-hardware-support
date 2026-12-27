import QtQuick
import QtCore
import QtTest
import "../../qml" as Uke

Item {
    property bool settingsReady: {
        Qt.application.organization = "UkeKeyboardTest"
        return true
    }
    width: 1050
    height: 630
    QtObject {
        id: sink
        signal ukePreferencesChanged()
        signal desktopHintsReady(int serial, var pairs)
        property int requested: 0
        function requestDesktopHints(serial) { requested = serial }
        property var events: []
        function desktopKey(code, down) { events.push([code, down]) }
        function desktopShortcut(code) { events.push([code]) }
        function cancelDesktopTouch() {}
        function desktopTouch(points) { return 0 }
        function desktopButton(code, down) {}
    }
    Uke.DesktopDeck {
        id: deck
        anchors.fill: parent
        nativePanel: sink
        keycaps: []
        keyboardFraction: 0.55
        clipboardAvailable: true
        onShareRequested: percent => keyboardFraction = percent / 100
    }
    Uke.DesktopActions {
        id: assignments
        actionSlots: deck.pcSettings.actionSlots
        onSaveAssignments: names => {
            control.setValue("actionSlots", names)
            control.sync()
            sink.ukePreferencesChanged()
        }
    }
    Component { id: actions; Uke.ActionEditor { width: 350 } }
    Settings { id: control; category: "PCKeyboard" }
    TestCase {
        name: "DesktopDeck"
        when: windowShown
        function part(name) {
            const item = findChild(deck, name)
            verify(item !== null, name)
            return item
        }
        function init() {
            deck.fnLocked = false
            assignments.resetAssignments()
            deck.pcSettings.ansi = false
            deck.pcSettings.numberPad = false
            deck.pcSettings.modifiers = true
            deck.lockMask = 0
            deck.keycaps = []
            deck.padSettings.padAbove = false
            deck.padSettings.touchpadWidth = 0.56
            deck.padSettings.sideControls = true
            deck.padSettings.fitSideControls = false
            deck.keyboardFraction = 0.55
            deck.touchLayout = false
            sink.events = []
            wait(30)
        }
        function test_complete_data() {
            const cases = []
            for (const ansi of [false, true])
                for (const w of [780, 1280, 1920])
                    cases.push({tag: (ansi ? "ansi" : "iso") + w, ansi: ansi, w: w})
            return cases
        }
        function test_complete(row) {
            deck.parent.width = row.w
            deck.pcSettings.ansi = row.ansi
            deck.pcSettings.numberPad = true
            wait(35)
            const keys = []
            function collect(parent) {
                for (const item of parent.children) {
                    if (!item.visible)
                        continue
                    if (/^pc-key-[0-9]+$/.test(item.objectName))
                        keys.push(item)
                    else
                        collect(item)
                }
            }
            collect(deck)
            const fn = part("pc-fn")
            compare(keys.length + 1, row.ansi ? 104 : 105)
            const x = fn.mapToItem(deck, 0, 0).x
            verify(x > part("pc-key-100").mapToItem(deck, 0, 0).x)
            verify(x < part("pc-key-127").mapToItem(deck, 0, 0).x)
            verify(!findChild(deck, "pc-key-126"))
            fn.setHeld(true)
            fn.setHeld(false)
            verify(fn.latched)
            fn.setHeld(true)
            fn.setHeld(false)
            compare(sink.events, [])
            const codes = new Set()
            for (const key of keys) {
                const code = Number(key.objectName.slice(7))
                verify(!codes.has(code), key.objectName)
                codes.add(code)
                const p = key.mapToItem(deck, 0, 0)
                verify(key.width > 14 && key.height > 10, key.objectName + " " + key.width + "x" + key.height)
                verify(p.x >= -1 && p.x + key.width <= deck.width + 1, key.objectName)
                if (key.enabled) {
                    key.setHeld(true)
                    key.setHeld(false)
                    compare(sink.events.slice(-2), [[code, true], [code, false]])
                }
            }
            compare(codes.has(86), !row.ansi)
            const enter = part("pc-key-28")
            const tab = part("pc-key-15")
            const caps = part("pc-key-58")
            const adjacent = part("pc-key-43")
            compare(adjacent.mapToItem(deck, 0, 0).y, (row.ansi ? tab : caps).mapToItem(deck, 0, 0).y)
            compare(enter.isoShoulder === 0, row.ansi)
            compare(enter.height, row.ansi ? caps.height : tab.height + deck.gap + caps.height)
            verify(part("pc-key-96").height > part("pc-key-83").height * 1.8)
            verify(part("pc-key-82").width > part("pc-key-83").width * 1.8)
        }
        function cleanup() { deck.parent.width = 1050 }
        function test_hintsAndLocks() {
            const caps = Array(87 * 4).fill("")
            caps[46 * 4] = "c"
            caps[46 * 4 + 1] = "C"
            deck.keycaps = caps
            deck.pcSettings.numberPad = true
            deck.lockMask = 7
            for (const code of [58, 69, 70])
                verify(part("pc-key-" + code).latched)
            const c = part("pc-key-46")
            compare(c.caption, "C")
            part("pc-key-42").setHeld(true)
            compare(c.caption, "c")
            part("pc-key-42").setHeld(false)
            const ctrl = part("pc-key-29")
            ctrl.setHeld(true)
            compare(c.hint, qsTranslate("DesktopDeck", "Copy"))
            ctrl.setHeld(false)
            compare(c.hint, "")
            const meta = part("pc-key-125")
            meta.setHeld(true)
            tryCompare(sink, "requested", deck.hintSerial)
            const serial = sink.requested
            sink.desktopHintsReady(serial, ["67", "Assigned", String(Qt.Key_Left), "Left"])
            compare(c.hint, "Assigned")
            compare(part("pc-key-105").hint, "Left")
            meta.setHeld(false)
            meta.setHeld(true)
            sink.desktopHintsReady(serial, ["67", "Stale"])
            compare(c.hint, "")
            deck.touchLayout = true
            tryCompare(deck, "metaHeld", false)
            compare(sink.events.slice(-1), [[125, false]])
        }
        function test_releaseOnRebuild() {
            deck.pcSettings.numberPad = true
            part("pc-key-78").setHeld(true)
            deck.pcSettings.numberPad = false
            tryVerify(() => sink.events.length === 2)
            compare(sink.events, [[78, true], [78, false]])
            part("pc-key-97").setHeld(true)
            deck.pcSettings.ansi = true
            tryCompare(deck, "ctrlHeld", false)
            compare(sink.events.slice(2), [[97, true], [97, false]])
        }
        function test_isoGap() {
            const enter = part("pc-key-28")
            const comma = part("pc-key-43")
            const p = comma.mapToItem(enter, comma.width, 0)
            verify(p.y - enter.isoStepHeight >= 2, "vertical gap under Enter shoulder")
            verify(enter.isoShoulder - p.x >= 2, "horizontal gap next to Enter stem")
        }
        function test_controlRefresh() {
            deck.padSettings.sync()
            control.setValue("padAbove", true)
            control.setValue("touchpadWidth", 0.72)
            control.setValue("pointerSpeed", 1.7)
            control.setValue("dragLock", true)
            control.setValue("naturalScrolling", true)
            control.sync()
            sink.ukePreferencesChanged()
            compare(deck.reversed, true)
            compare(deck.padSettings.dragLock, true)
            compare(deck.padSettings.naturalScrolling, true)
            compare(deck.padSettings.pointerSpeed, 1.7)
            tryCompare(part("pc-touchpad"), "width", Math.round(deck.width * 0.72))
        }
        function test_label_sizes() {
            const caps = Array(87 * 4).fill("")
            caps[30 * 4] = "a"
            deck.keycaps = caps
            const letter = part("pc-key-30")
            const label = letter.contentItem.children.find(child => child.text === "a")
            verify(!!label)
            const small = label.font.pixelSize
            deck.letterScale = 1.25
            const medium = label.font.pixelSize
            deck.letterScale = 1.5
            verify(label.font.pixelSize > medium && medium > small)
            deck.letterScale = 1
        }
        function test_editActions() {
            const editor = createTemporaryObject(actions, deck.parent, {deck: assignments})
            verify(!!editor)
            const slot = findChild(editor, "action-slot")
            const choice = findChild(editor, "action-choice")
            compare(slot.count, 18)
            compare(choice.count, 12)
            slot.currentIndex = 1
            compare(choice.currentIndex, 1)
            deck.fnLocked = true
            const f2 = part("pc-key-60")
            f2.setHeld(true)
            choice.activated(7)
            f2.setHeld(false)
            compare(sink.events, [[114, true], [114, false]])
            verify(f2.symbol.toString().endsWith("/play-pause.svg"))
            f2.setHeld(true)
            f2.setHeld(false)
            compare(sink.events.slice(-2), [[164, true], [164, false]])
            assignments.assign(1, 15)
            compare(choice.currentIndex, 7)
            slot.currentIndex = 12
            compare(choice.count, 16)
            choice.activated(15)
            tryVerify(() => !findChild(deck, "pad-copy"))
            slot.currentIndex = 15
            part("pad-volume-up").setHeld(true)
            choice.activated(11)
            tryVerify(() => sink.events.length === 6)
            compare(sink.events.slice(-2), [[115, true], [115, false]])
            part("pad-calculator").setHeld(true)
            part("pad-calculator").setHeld(false)
            compare(sink.events.slice(-2), [[140, true], [140, false]])
            deck.pcSettings.sync()
            control.sync()
            compare(control.value("actionSlots").split("|")[15], "calculator")
            deck.pcSettings.actionSlots = "hidden|../foo|999"
            verify(f2.symbol.toString().endsWith("/volume-down.svg"))
            findChild(editor, "action-reset").clicked()
            compare(deck.pcSettings.actionSlots, "")
            verify(!!part("pad-copy"))
        }
        function test_width() {
            const pad = part("pc-touchpad")
            const copy = part("pad-copy")
            copy.setHeld(true)
            copy.setHeld(false)
            compare(sink.events, [[46]])
            part("pad-volume-up").setHeld(true)
            part("pad-volume-up").setHeld(false)
            compare(sink.events.slice(1), [[115, true], [115, false]])
            deck.padSettings.touchpadWidth = 0.9
            tryVerify(() => !findChild(deck, "pad-copy"))
            deck.padSettings.touchpadWidth = 1
            tryCompare(pad, "width", deck.width)
            deck.padSettings.fitSideControls = true
            tryCompare(pad, "width", deck.width - 164)
            tryVerify(() => part("pad-volume-up").width >= 60)
            tryVerify(() => part("pad-copy").width >= 60)
            compare(deck.padSettings.touchpadWidth, 1)
            deck.keyboardFraction = 0
            tryCompare(pad, "width", deck.width)
        }
        function test_reverse() {
            const pad = part("pc-touchpad-area")
            const keys = part("pc-keys")
            const divider = part("pc-divider")
            compare(keys.y, 0)
            compare(pad.y, keys.height + divider.height)
            deck.padSettings.padAbove = true
            compare(pad.y, 0)
            compare(keys.y, pad.height + divider.height)
            deck.touchLayout = true
            deck.keyboardFraction = 0.4
            tryCompare(deck.keyboardHost, "height", Math.round((deck.height - divider.height) * 0.4))
        }
        function test_drag() {
            const divider = part("pc-divider")
            mouseDrag(divider, 180, 10, 0, -140, Qt.LeftButton)
            tryCompare(deck, "keyboardFraction", 0.4)
            deck.padSettings.padAbove = true
            mouseDrag(divider, 180, 10, 0, -160, Qt.LeftButton)
            tryCompare(deck, "keyboardFraction", 0.7)
        }
    }
}
