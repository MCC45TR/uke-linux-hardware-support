// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Uke
TestCase {
    name: "FaceStatus"
    when: windowShown
    width: 420
    height: 800
    visible: true
    function i18n(text, ...args) { return text }
    QtObject {
        id: state
        property var faceUnlock: ({})
        property string lastAction: ""
        function runFaceUnlock(action) { lastAction = action }
        function cancelFaceEnrollment() {}
    }
    Uke.FaceUnlockPanel { id: panel; settings: state; readOnly: false; width: parent.width }
    function init() {
        state.faceUnlock = {}
        panel.readOnly = false
    }
    function test_waitForAuthorization() {
        const progress = findChild(panel, "faceEnrollmentProgress")
        state.faceUnlock = {available:true, guided:true, busy:true, instructions:"Authenticate"}
        compare(progress.indeterminate, false)
        compare(progress.value, 0)
        const waiting = findChild(panel, "faceWaitingIcon")
        verify(waiting && waiting.visible)
        compare(findChild(panel, "faceInstructionText").text, "Authenticate")
        state.faceUnlock = {available:true, guided:true, busy:true, preview:"frame", accepted:1}
        verify(!waiting.visible)
        compare(progress.value, 1)
        state.faceUnlock = {available:true, busy:false}
        verify(!waiting.visible)
    }
    function test_firstLogin() {
        for (const status of [{available:false}, {available:true,enrolled:true},
                              {available:true,enrolled:false}]) {
            panel.enrollOnReady = true
            state.lastAction = ""
            state.faceUnlock = {busy:true}
            verify(panel.enrollOnReady)
            state.faceUnlock = status
            tryCompare(panel, "enrollOnReady", false)
            wait(10)
            compare(state.lastAction, status.enrolled === false ? "enroll" : "")
            state.lastAction = ""
            state.faceUnlock = {available:true,enrolled:false}
            wait(10)
            compare(state.lastAction, "")
        }
    }
    function test_light() {
        const light = findChild(panel, "faceLight")
        const boost = findChild(panel, "faceBoost")
        state.faceUnlock = {available:true}
        verify(!light.checked && !boost.visible)
        light.click()
        compare(state.lastAction, "light-on")
        state.faceUnlock = {available:true, light:true}
        verify(boost.visible && !boost.checked)
        boost.click()
        compare(state.lastAction, "boost-on")
        state.faceUnlock = {available:true, light:true, boost:true, busy:true}
        verify(!light.enabled && !boost.enabled)
        state.faceUnlock = {available:true, light:true, boost:true}
        boost.click()
        compare(state.lastAction, "boost-off")
        light.click()
        compare(state.lastAction, "light-off")
        panel.readOnly = true
        verify(!light.enabled && !boost.enabled)
    }
    function test_movement() {
        const toggle = findChild(panel, "faceRequireMotion")
        const progress = findChild(panel, "faceEnrollmentProgress")
        verify(!toggle.enabled)
        compare(progress.to, 5)
        state.faceUnlock = {available:true, enrolled:true, requireMotion:true}
        verify(toggle.enabled && toggle.checked)
        toggle.click()
        compare(state.lastAction, "face-only")
        state.faceUnlock = {available:true, enrolled:true, busy:true, requireMotion:true}
        verify(!toggle.enabled)
        state.faceUnlock = {available:true, enrolled:true, busy:false, requireMotion:true}
        verify(toggle.checked)
        state.faceUnlock = {available:true, enrolled:true, requireMotion:false}
        verify(!toggle.checked)
        compare(progress.to, 3)
        toggle.click()
        compare(state.lastAction, "require-motion")
        state.faceUnlock = {available:true, guided:true, busy:true, requireMotion:false, accepted:2}
        verify(!toggle.visible)
        compare(progress.value, 2)
        compare(progress.to, 3)
        state.faceUnlock = {available:true, enrolled:false}
        verify(toggle.checked)
        panel.readOnly = true
        verify(!toggle.enabled)
    }
    function test_fullFrame() {
        const border = findChild(panel, "faceFrameBorder")
        for (const aspect of [4 / 3, 3 / 4]) {
            state.faceUnlock = {available:true, guided:true, busy:true, previewAspect:aspect}
            tryVerify(() => border.width > 0 && border.height > 0)
            compare(border.width, border.parent.width)
            compare(border.height, border.parent.height)
            verify(Math.abs(border.width / border.height - aspect) < 0.01)
        }
    }
    function test_figures() {
        const picture = findChild(panel, "faceInstructionFigure")
        const label = findChild(panel, "faceInstructionText")
        for (const w of [320, 850]) {
            width = w
            for (const pose of ["front", "blink", "turn", "light", "center", "closer", "hold", "solo"]) {
                state.faceUnlock = {available:true, guided:true, busy:true, figure:pose, turnRight:false,
                    instructions:"Keep your eyes, nose and mouth in view."}
                tryCompare(picture, "status", Image.Ready)
                verify(picture.source.toString().endsWith("/face/" + pose + ".svg"))
                verify(!picture.mirror)
                verify(label.visible && label.width > 0)
                const preview = findChild(panel, "faceEnrollmentPreview")
                tryVerify(() => preview.mapToItem(panel, preview.width, 0).x <= panel.width + 1)
                tryVerify(() => label.mapToItem(panel, label.width, 0).x <= panel.width + 1)
            }
            state.faceUnlock = {available:true, guided:true, busy:true, figure:"turn", turnRight:true}
            tryCompare(picture, "mirror", true)
            state.faceUnlock = {available:true, busy:false}
            tryCompare(picture, "status", Image.Null)
        }
        width = 420
    }
    function test_gates() {
        const enroll = findChild(panel, "faceEnrollmentButton")
        verify(!!enroll)
        verify(!enroll.enabled)
        for (const status of [{busy:true}, {available:false}, {available:true,busy:true}, {available:"false"}]) {
            state.faceUnlock = status
            verify(!enroll.enabled)
        }
        state.faceUnlock = {available:true, busy:false}
        verify(enroll.enabled)
        panel.readOnly = true
        verify(!enroll.enabled)
    }
}
