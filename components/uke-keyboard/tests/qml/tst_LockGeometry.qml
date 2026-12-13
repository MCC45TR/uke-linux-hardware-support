import QtQuick
import QtTest
import "../../qml/LockGeometry.js" as Lock

TestCase {
    name: "LockGeometry"

    function test_rejectedPassword_data() {
        return [
            {tag: "scale3", output: 427, bottom: 318, cursorBottom: 312},
            {tag: "scale2.5", output: 854, bottom: 531, cursorBottom: 525},
            {tag: "tallerPrompt", output: 600, bottom: 462, cursorBottom: 456}
        ]
    }
    function test_rejectedPassword(row) {
        const room = row.output - row.cursorBottom - 18
        const h = Lock.height(row.output, row.output, room)
        verify(h >= 80)
        verify(row.output - h >= row.bottom + 10)
        if (row.tag !== "tallerPrompt")
            verify(row.output - Lock.height(row.output, 0, 0) >= row.bottom + 10)
    }
    function test_loginWithoutScreenLocker_data() {
        return [
            {tag: "compact", output: 427, cursorBottom: 299},
            {tag: "tablet", output: 854, cursorBottom: 512}
        ]
    }
    function test_loginWithoutScreenLocker(row) {
        const h = Lock.height(row.output, 0, 0)
        verify(h >= 80)
        verify(row.output - h >= row.cursorBottom + 18)
    }

    function test_switchedOutput() {
        compare(Lock.height(427, 854, 310), Lock.height(427, 0, 0))
        compare(Lock.height(854, 427, 97), Lock.height(854, 0, 0))
    }
}
