// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import org.uke.stageactivation 1.0

TestCase {
    name: "Stage"
    StageModel { id: model }
    StageModel { id: restored }
    function test_order() {
        restored.plan("a", [], false, 0, null)
        compare(restored.order("a", true).length, 0)
        const a = model.cardKey([editor, other])
        const b = model.cardKey([browser])
        verify(a.length === 64 && a !== b)
        compare(a, model.cardKey([other]))
        compare(model.cardKey([browser, other]), model.cardKey([editor, browser]))
        model.setOrder("a", [b, a], true)
        compare(restored.order("a", true).join(","), [b, a].join(","))
        compare(restored.order("a", false).length, 0)
        model.setOrder("b", [a, b], false)
        compare(model.order("b", false).length, 2)
        compare(restored.order("b", true).length, 0)
        model.setOrder("a", [], true)
        compare(restored.order("a", true).length, 0)
    }
    component Client: QtObject {
        property bool minimized: false
        property string desktopFileName
        property string resourceClass
        property bool deleted: false
    }
    Client { id: editor; desktopFileName: "editor" }
    Client { id: other; desktopFileName: "editor" }
    Client { id: browser; desktopFileName: "web" }
    Client { id: legacyEditor; resourceClass: "editor" }
    Client { id: unknownOne }
    Client { id: unknownTwo }
    function test_applicationFallback() {
        const rows = model.plan("fallback", [unknownOne, editor, unknownTwo, legacyEditor], false, 1, legacyEditor)
        compare(rows.length, 3)
        compare(rows[0].length, 2)
        compare(rows[0][0], legacyEditor)
        compare(rows[0][1], editor)
        compare(rows[1][0], unknownOne)
        compare(rows[2][0], unknownTwo)
    }
    function test_scope() {
        const list = [editor, browser, other]
        const group = model.plan("screen1", list, false, 1, editor)
        compare(group.length, 2)
        compare(group[0].length, 2)
        compare(group[0][1], other)
        compare(model.plan("screen1", list, false, 2, browser)[0].length, 3)
        compare(model.plan("screen2", list, false, 1, browser)[0].length, 1)
        compare(model.plan("screen1", [editor, browser], false, 0, null)[0].length, 2)
    }
    function test_ownership() {
        other.minimized = true
        model.park(other, true)
        model.park(editor, true)
        verify(!model.owned(other))
        verify(model.owned(editor))
        verify(editor.minimized)
        model.restore()
        verify(!editor.minimized)
        verify(other.minimized)
    }
}
