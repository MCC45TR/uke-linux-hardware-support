// SPDX-License-Identifier: GPL-2.0-or-later
import QtQuick
import QtTest
import "../../qml" as Keyboard

Item {
    id: scene
    width: 720
    height: 480
    property real gridVal: 0
    property int opens: 0
    property int requests: 0
    property bool settle: true
    property QtObject effect: QtObject {
        function activate() {
            scene.state = scene.settle ? "overview" : "initial"
            scene.gridVal = 0
        }
    }
    function gridOpened(entry) { opens++ }
    function gridFocused(entry) { requests++ }

    TextInput {
        id: nativeEditor
        y: 150
        width: 360
        height: 32
        readOnly: scene.gridVal === 1
    }

    Keyboard.GridSearch {
        id: search
        bridge: scene
        sceneRoot: scene
        editor: nativeEditor
    }

    TestCase {
        name: "GridSearch"
        when: windowShown
        function test_search() {
            verify(!search.item)
            scene.gridVal = 0.5
            verify(!search.item)
            scene.state = "grid"
            scene.gridVal = 1
            tryCompare(scene, "opens", 1)
            compare(scene.requests, 0)
            compare(search.width, nativeEditor.width)
            compare(search.x, 180)
            mouseClick(search.item, 180, 15)
            tryCompare(scene, "requests", 1)
            verify(nativeEditor.activeFocus)
            verify(!search.item)
            scene.state = "grid"
            scene.gridVal = 1
            tryCompare(scene, "opens", 2)
            scene.settle = false
            mouseClick(search.item, 180, 15)
            tryCompare(scene, "state", "initial")
            tryCompare(search, "pending", false)
            compare(scene.requests, 1)
        }
    }
}
