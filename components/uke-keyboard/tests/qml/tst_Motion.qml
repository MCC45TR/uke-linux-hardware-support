import QtTest
import "../../qml/Motion.js" as Motion

TestCase {
    name: "KeyboardMotion"
    function test_frames() {
        for (const hz of [30, 48, 59.94, 60, 90, 120, 144]) {
            compare(Motion.duration(0, hz), 0)
            compare(Motion.duration(1, hz), Math.round(1000 / hz))
            for (const ms of [65, 120, 175, 245]) {
                const aligned = Motion.duration(ms, hz)
                verify(Math.abs(aligned - ms) <= 500 / hz + 0.5)
                const frames = aligned * hz / 1000
                verify(Math.abs(frames - Math.round(frames)) <= hz / 2000 + 0.00001)
            }
        }
        compare(Motion.duration(125, NaN), Motion.duration(125, 60))
        compare(Motion.duration(125, 0), Motion.duration(125, 60))
    }
}
