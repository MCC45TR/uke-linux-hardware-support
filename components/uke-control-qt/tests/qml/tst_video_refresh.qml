// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Dialogs
import QtTest
import "../../src/qml" as Uke

TestCase {
    name: "VideoRefresh"
    when: windowShown
    width: 900
    height: 1200
    visible: true

    function i18n(text, ...args) {
        for (let index = 0; index < args.length; ++index)
            text = text.replace("%" + (index + 1), args[index])
        return text
    }
    function i18nc(context, text, ...args) { return i18n(text, ...args) }

    QtObject {
        id: backend
        property bool readOnly: false
        property bool simulation: false
    }
    QtObject {
        id: settings
        property bool busy: false
        property var desktopDisplay: ({
            manualBrightness: 40, rotationPolicy: "always", available: true,
            liveVrr: false, message: "", ambientProfiles: []
        })
        property var miracast: ({receivers: [], scanning: false, receiving: false, androidAutoAvailable: false, androidAutoActive: false, sharing: false, status: ""})
        property var topic: ({changes: []})
        property var hardwarePolicies: ({})
        property var displayResources: ({})
        property var videoRefresh: ({available: true, busy: false, error: ""})
        property var chosenFiles: []
        function nativeLinks() { return [] }
        function localPath(file) { return decodeURIComponent(file.toString()).replace(/^file:\/\//, "") }
        function playVideosWithMatchedRefresh(files) {
            chosenFiles = Array.from(files, file => file.toString())
        }
    }

    Uke.DisplayPreferencesPanel {
        id: panel
        width: parent.width
        settings: settings
        appWindow: ({})
    }

    function init() {
        panel.videoQueue = []
        settings.chosenFiles = []
        settings.videoRefresh = {available: true, busy: false, error: ""}
    }

    function test_videoRoute() {
        panel.sectionId = "video"
        verify(findChild(panel, "playVideoWithMatchedRefresh").visible)
        verify(!findChild(panel, "screenBrightness").visible)
        verify(!findChild(panel, "rotationLegacy").visible)
        compare(settings.chosenFiles, [])
        verify(!findChild(panel, "refreshVideoPicker").visible)
        panel.sectionId = ""
    }

    function test_singleVideoAndBusyState() {
        const action = findChild(panel, "playVideoWithMatchedRefresh")
        const dialog = findChild(panel, "refreshVideoPicker")
        verify(action.visible && action.enabled)
        compare(dialog.fileMode, FileDialog.OpenFile)
        action.clicked()
        tryCompare(dialog, "visible", true)
        const localFile = Qt.resolvedUrl("tst_video_refresh.qml")
        dialog.selectedFile = localFile
        dialog.accepted()
        compare(settings.chosenFiles, [localFile.toString()])
        dialog.close()
        settings.videoRefresh = {available: true, busy: true, error: ""}
        verify(action.visible && !action.enabled)
        settings.videoRefresh = {available: false, busy: false, error: ""}
        verify(!action.visible)
    }

    function test_addRemoveAndPlayInSelectionOrder() {
        const add = findChild(panel, "addVideoToQueue")
        const dialog = findChild(panel, "refreshVideoPicker")
        const play = findChild(panel, "playVideoWithMatchedRefresh")
        const first = Qt.resolvedUrl("tst_video_refresh.qml")
        const second = Qt.resolvedUrl("tst_shader_retention.qml")
        for (const file of [first, second]) {
            add.clicked()
            tryCompare(dialog, "visible", true)
            dialog.selectedFile = file
            dialog.accepted()
            dialog.close()
        }
        compare(settings.chosenFiles, [])
        play.clicked()
        compare(settings.chosenFiles, [first.toString(), second.toString()])
        verify(!dialog.visible)
        const remove = findChild(panel, "removeQueuedVideo0")
        verify(remove.visible && remove.enabled)
        remove.clicked()
        play.clicked()
        compare(settings.chosenFiles, [second.toString()])
    }
}
