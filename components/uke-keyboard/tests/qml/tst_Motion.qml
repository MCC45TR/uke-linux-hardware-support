import QtTest
import "../../qml/Motion.js" as Motion

TestCase {
    name: "KeyboardMotion"
    function test_output_rate() {
        for (const hz of [30, 48, 59.94, 60, 90, 120, 144])
            compare(Motion.rate(hz), hz)
        for (const missing of [undefined, null, NaN, Infinity, -1, 0, "144"])
            compare(Motion.rate(missing), 60)
    }

    function test_forecast() {
        for (const hz of [30, 60, 90, 120, 144]) {
            const nominal = Motion.period(hz)
            compare(Motion.forecast(0, 0, hz), nominal)
            let estimate = nominal
            for (let i = 0; i < 12; ++i)
                estimate = Motion.forecast(estimate, 1.12 * nominal, hz)
            verify(estimate > 1.1 * nominal && estimate < 1.12 * nominal)
            compare(Motion.forecast(estimate, 900, hz), estimate)
            verify(Motion.forecast(estimate, 2 * nominal, hz) < estimate)
        }
        compare(Motion.forecast(1000 / 60, NaN, 120), 1000 / 120)
    }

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
