// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import org.uke.stageeffect 1.0

TestCase {
    name: "Stage"
    StageModel { id: model }
    component Client: QtObject {
        property bool minimized: false
        property string desktopFileName
        property bool deleted: false
    }
    Client { id: editor; desktopFileName: "editor" }
    Client { id: other; desktopFileName: "editor" }
    Client { id: browser; desktopFileName: "web" }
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
