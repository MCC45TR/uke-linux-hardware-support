// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Uke

TestCase {
    name: "ImmersiveMedia"
    when: windowShown
    width: 390
    height: 740
    visible: true
    function i18n(text) { return text }
    QtObject {
        id: mediaBackend
        property bool busy: false
        property bool vision: false
        property bool atmos: false
        property string name: ""
        property string status: ""
        function stop() { busy = false }
    }
    QtObject {
        id: controller
        property var immersiveMedia: mediaBackend
        property var request: null
        function playMedia(sdr, phones) { request = [sdr, phones] }
    }
    Uke.ImmersiveMediaPanel {
        id: panel
        settings: controller
        readOnly: false
        width: parent.width
    }
    function test_modes() {
        const play = findChild(panel, "playMedia")
        const choose = findChild(panel, "chooseMedia")
        const vision = findChild(panel, "visionOutput")
        const atmos = findChild(panel, "atmosOutput")
        verify(!play.enabled && choose.enabled)
        verify(!vision.visible && !atmos.visible)
        mediaBackend.vision = true
        verify(play.enabled && vision.visible && !atmos.visible)
        mediaBackend.atmos = true
        verify(atmos.visible)
        vision.activated(1)
        atmos.activated(1)
        play.clicked()
        compare(controller.request, [true, true])
        mediaBackend.busy = true
        verify(!play.enabled && !choose.enabled)
        findChild(panel, "stopMedia").clicked()
        verify(play.enabled)
        panel.readOnly = true
        verify(!play.enabled && !choose.enabled && !vision.enabled && !atmos.enabled)
    }
}
