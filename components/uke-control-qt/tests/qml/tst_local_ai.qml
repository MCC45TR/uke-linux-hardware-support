// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Uke

TestCase {
    name: "LocalAi"
    when: windowShown
    width: 420
    height: 800
    visible: true

    function i18n(text) { return text }

    QtObject {
        id: session
        property bool available: true
        property bool vulkanAvailable: true
        property bool busy: false
        property string message: ""
        property string answer: ""
        property bool canceled: false
        function cancel() { canceled = true }
    }
    QtObject {
        id: settings
        property var localAi: session
        property var request: null
        function localPath(file) { return file.toString() }
        function runLocalAi(file, prompt, vulkan) {
            request = { file: file.toString(), prompt: prompt, vulkan: vulkan }
        }
    }
    Uke.LocalAiPanel {
        id: panel
        settings: settings
        readOnly: false
        width: parent.width
    }

    function test_modelProcessorAnswerAndCancel() {
        const generate = findChild(panel, "generateLocalAiAnswer")
        const choose = findChild(panel, "chooseLocalAiModel")
        const dialog = findChild(panel, "localAiModelPicker")
        const processor = findChild(panel, "localAiProcessor")
        const prompt = findChild(panel, "localAiPrompt")
        const answer = findChild(panel, "localAiAnswer")
        const cancel = findChild(panel, "cancelLocalAi")
        verify(!generate.enabled)
        choose.clicked()
        tryCompare(dialog, "visible", true)
        const file = Qt.resolvedUrl("tst_local_ai.qml")
        dialog.selectedFile = file
        dialog.accepted()
        dialog.close()
        prompt.text = "Name a color."
        verify(generate.enabled)
        generate.clicked()
        compare(settings.request, { file: file.toString(), prompt: prompt.text, vulkan: false })
        processor.activated(1)
        generate.clicked()
        compare(settings.request.vulkan, true)
        session.busy = true
        verify(!generate.enabled && cancel.visible)
        session.answer = "<b>Blue</b>"
        verify(answer.visible)
        compare(answer.textFormat, TextEdit.PlainText)
        compare(answer.text, "<b>Blue</b>")
        cancel.clicked()
        verify(session.canceled)
        session.busy = false
        panel.readOnly = true
        verify(!generate.enabled && !choose.enabled)
    }
}
