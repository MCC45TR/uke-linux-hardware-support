import QtQuick
import QtTest
import "../../qml" as Keyboard

Item {
    width: 720
    height: 320
    QtObject {
        id: backend
        property int status: 0
        property int holds: 0
        property int cancels: 0
        property var frames: []
        function desktopTouch(points) { frames.push(points.slice()); return status }
        function cancelDesktopTouch() { cancels++ }
        function holdDesktopTouch() { holds++ }
        function desktopButton(code, pressed) {}
    }
    Keyboard.DesktopTouchpad {
        id: pad
        anchors.fill: parent
        nativePanel: backend
    }

    TestCase {
        name: "PadTimers"
        when: windowShown
        function init() {
            pad.settings.dragLock = false
            backend.cancels = 0
            backend.frames = []
            backend.holds = 0
        }
        function test_retouch_cancels_pending_release() {
            const target = findChild(pad, "pc-touchpad")
            const finger = touchEvent(target)
            backend.status = 4
            finger.press(0, target, 100, 80).commit()
            backend.status = 8
            finger.release(0, target, 100, 80).commit()
            compare(backend.frames[0].length, 3)
            compare(backend.frames[backend.frames.length - 1], [])
            wait(80)
            backend.status = 0
            finger.press(0, target, 99, 79).commit()
            finger.move(0, target, 138, 79).commit()
            wait(460)
            compare(backend.cancels, 0)
            compare(backend.holds, 0)
            backend.status = 1
            finger.release(0, target, 138, 79).commit()
            tryCompare(backend, "cancels", 1, 700)
        }
        function test_single_tap_release() {
            const target = findChild(pad, "pc-touchpad")
            const finger = touchEvent(target)
            pad.settings.dragLock = true
            backend.status = 4
            finger.press(0, target, 60, 50).commit()
            backend.status = 8
            finger.release(0, target, 60, 50).commit()
            tryCompare(backend, "cancels", 1, 600)
            compare(backend.holds, 0)
        }
        function test_hold_jitter_does_not_restart_timer() {
            const target = findChild(pad, "pc-touchpad")
            const finger = touchEvent(target)
            backend.status = 4
            finger.press(0, target, 60, 50).commit()
            for (let i = 0; i < 6; i++) {
                wait(85)
                finger.move(0, target, 61 + (i % 2), 50).commit()
            }
            backend.status = 0
            finger.release(0, target, 62, 50).commit()
            compare(backend.holds, 1)
        }
    }
}
