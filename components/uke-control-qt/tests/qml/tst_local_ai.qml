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

    function i18n(text, ...args) {
        for (let i = 0; i < args.length; ++i)
            text = text.replace("%" + (i + 1), args[i])
        return text
    }

    QtObject {
        id: session
        property bool available: true
        property bool vulkanAvailable: true
        property bool busy: false
        property string message: ""
        property string answer: ""
        property var timings: ({})
        property bool canceled: false
        function cancel() { canceled = true }
    }
    QtObject {
        id: settings
        property var localAi: session
        property var request: null
        function localPath(file) { return file.toString() }
        function runLocalAi(file, prompt, vulkan, context, cache, layers) {
            request = { file: file.toString(), prompt, vulkan, context, cache, layers }
        }
    }
    Uke.LocalAiPanel {
        id: panel
        settings: settings
        readOnly: false
        width: parent.width
    }

    function test_timingRows() {
        const cpu = findChild(panel, "localAiCpuTiming")
        const gpu = findChild(panel, "localAiVulkanTiming")
        const cpuSample = {loadMs: 420, firstResponseMs: 35, responseMs: 210, layers: ""}
        verify(!cpu.visible && !gpu.visible)
        session.timings = {cpu: cpuSample}
        verify(cpu.visible && !gpu.visible)
        compare(cpu.text, "CPU · Ready in 420 ms · First output in 35 ms · Response took 210 ms")
        session.timings = {
            cpu: cpuSample,
            vulkan: {loadMs: 530, firstResponseMs: 48, responseMs: 245, layers: "6"}
        }
        verify(cpu.visible && gpu.visible)
        compare(gpu.text, "Requested preference · Adreno Vulkan (layer limit 6) · Ready in 530 ms · First output in 48 ms · Response took 245 ms")
        panel.width = 320
        verify(cpu.visible && gpu.visible)
        session.timings = ({})
        verify(!cpu.visible && !gpu.visible)
        panel.width = Qt.binding(() => panel.parent.width)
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
        compare(settings.request, { file: file.toString(), prompt: prompt.text, vulkan: false,
                                    context: 1024, cache: "", layers: "" })
        processor.activated(1)
        generate.clicked()
        compare(settings.request.vulkan, true)
        compare(settings.request.layers, "")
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
        panel.readOnly = false
    }

    function test_inferenceOptionsAndValidation() {
        const generate = findChild(panel, "generateLocalAiAnswer")
        const processor = findChild(panel, "localAiProcessor")
        const placement = findChild(panel, "localAiPlacement")
        const limit = findChild(panel, "localAiGpuLimit")
        const context = findChild(panel, "localAiContext")
        const contextValue = findChild(panel, "localAiContextValue")
        const cache = findChild(panel, "localAiCache")
        const prompt = findChild(panel, "localAiPrompt")
        panel.modelFile = Qt.resolvedUrl("tst_local_ai.qml")
        prompt.text = "Name a color."

        context.activated(2)
        cache.activated(2)
        processor.activated(1)
        placement.activated(2)
        limit.text = "7"
        verify(limit.visible && generate.enabled)
        generate.clicked()
        compare(settings.request.context, 2048)
        compare(settings.request.cache, "q8_0")
        compare(settings.request.layers, "7")
        verify(settings.request.vulkan)

        limit.text = "2147483648"
        verify(!generate.enabled)
        processor.activated(0)
        verify(!placement.visible && !limit.visible && generate.enabled)
        generate.clicked()
        compare(settings.request.layers, "")
        verify(!settings.request.vulkan)

        context.activated(5)
        contextValue.text = "0"
        verify(contextValue.visible && !generate.enabled)
        contextValue.text = "3072"
        verify(generate.enabled)
        processor.activated(1)
        placement.activated(1)
        cache.activated(1)
        generate.clicked()
        compare(settings.request.context, 3072)
        compare(settings.request.cache, "f16")
        compare(settings.request.layers, "auto")
        session.busy = true
        verify(!context.enabled && !cache.enabled && !placement.enabled && !generate.enabled)
        session.busy = false
        context.activated(1)
        cache.activated(0)
        placement.activated(0)
        processor.activated(0)
        panel.modelFile = ""
        prompt.clear()
    }
}
