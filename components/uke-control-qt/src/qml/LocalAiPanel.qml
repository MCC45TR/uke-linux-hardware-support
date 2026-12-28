// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

SettingsSection {
    id: panel
    required property var settings
    required property bool readOnly
    readonly property var session: settings.localAi
    readonly property bool ready: session.available && !readOnly && !session.busy
    readonly property bool vulkan: session.vulkanAvailable && processorIndex === 1
    readonly property var contextPresets: [512, 1024, 2048, 4096, 8192]
    readonly property var cacheFormats: ["", "f16", "q8_0"]
    readonly property bool customContext: contextIndex === contextPresets.length
    readonly property bool limitedGpu: vulkan && placementIndex === 2
    readonly property bool validContext: !customContext || (contextValue.acceptableInput && Number(contextValue.text) <= 2147483647)
    readonly property bool validGpu: !limitedGpu || (gpuLimit.acceptableInput && Number(gpuLimit.text) <= 2147483647)
    readonly property var timings: session.timings
    property url modelFile
    property int processorIndex: 0
    property int contextIndex: 1
    property int cacheIndex: 0
    property int placementIndex: 0

    function timingText(processor, timing) {
        return i18n("%1 · Ready in %2 ms · First output in %3 ms · Response took %4 ms",
                    processor, timing.loadMs, timing.firstResponseMs, timing.responseMs)
    }

    FileDialog {
        id: chooser
        objectName: "localAiModelPicker"
        title: i18n("Choose a GGUF model")
        nameFilters: [i18n("GGUF models (*.gguf *.GGUF)")]
        onAccepted: panel.modelFile = selectedFile
    }
    SettingsNote {
        visible: !panel.session.available
        text: i18n("Install Fedora’s llama-cpp to use local models.")
    }
    FormCard.FormButtonDelegate {
        objectName: "chooseLocalAiModel"
        text: i18n("Choose a GGUF model")
        description: panel.settings.localPath(panel.modelFile).split("/").pop()
        enabled: panel.ready
        onClicked: chooser.open()
    }
    FormCard.FormComboBoxDelegate {
        id: processor
        objectName: "localAiProcessor"
        text: i18n("Processor")
        model: panel.session.vulkanAvailable ? [i18n("CPU"), i18n("Adreno Vulkan")] : [i18n("CPU")]
        currentIndex: panel.processorIndex
        enabled: panel.ready && model.length > 1
        displayMode: width < Kirigami.Units.gridUnit * 30
            ? FormCard.FormComboBoxDelegate.Dialog : FormCard.FormComboBoxDelegate.ComboBox
        onActivated: index => panel.processorIndex = index
    }
    FormCard.FormComboBoxDelegate {
        objectName: "localAiContext"
        text: i18n("Context window")
        description: i18n("The prompt and answer share this token budget.")
        model: panel.contextPresets.map(tokens => i18n("%1 tokens", tokens)).concat([i18n("Custom")])
        currentIndex: panel.contextIndex
        enabled: panel.ready
        displayMode: processor.displayMode
        onActivated: index => panel.contextIndex = index
    }
    FormCard.FormTextFieldDelegate {
        id: contextValue
        objectName: "localAiContextValue"
        label: i18n("Context size in tokens")
        text: "2048"
        inputMethodHints: Qt.ImhDigitsOnly
        validator: RegularExpressionValidator { regularExpression: /^[1-9][0-9]{0,9}$/ }
        visible: panel.customContext
        enabled: panel.ready
    }
    FormCard.FormComboBoxDelegate {
        objectName: "localAiCache"
        text: i18n("Key/value cache format")
        description: i18n("Q8 uses less memory on supported models and processors.")
        model: [i18n("Default"), i18n("F16"), i18n("Q8")]
        currentIndex: panel.cacheIndex
        enabled: panel.ready
        displayMode: processor.displayMode
        onActivated: index => panel.cacheIndex = index
    }
    FormCard.FormComboBoxDelegate {
        objectName: "localAiPlacement"
        text: i18n("Adreno model layers")
        model: [i18n("All layers"), i18n("Automatic"), i18n("Set a layer limit")]
        currentIndex: panel.placementIndex
        visible: panel.vulkan
        enabled: panel.ready
        displayMode: processor.displayMode
        onActivated: index => panel.placementIndex = index
    }
    FormCard.FormTextFieldDelegate {
        id: gpuLimit
        objectName: "localAiGpuLimit"
        label: i18n("GPU layer limit")
        text: "6"
        inputMethodHints: Qt.ImhDigitsOnly
        validator: RegularExpressionValidator { regularExpression: /^(0|[1-9][0-9]{0,9})$/ }
        visible: panel.limitedGpu
        enabled: panel.ready
    }
    SettingsNote {
        visible: !panel.validContext || !panel.validGpu
        text: !panel.validContext ? i18n("Enter a positive context size up to 2,147,483,647 tokens.")
                                  : i18n("Enter a GPU layer count from 0 to 2,147,483,647.")
    }
    Controls.TextArea {
        id: prompt
        objectName: "localAiPrompt"
        Accessible.name: i18n("Prompt")
        placeholderText: i18n("Enter a prompt")
        enabled: panel.ready
        Layout.fillWidth: true
        Layout.minimumHeight: Kirigami.Units.gridUnit * 4
        Layout.margins: Kirigami.Units.largeSpacing
        wrapMode: TextEdit.Wrap
        textFormat: TextEdit.PlainText
    }
    FormCard.FormButtonDelegate {
        objectName: "generateLocalAiAnswer"
        text: i18n("Generate answer")
        enabled: panel.ready && panel.validContext && panel.validGpu
            && panel.modelFile.toString().length > 0 && prompt.text.trim().length > 0
        onClicked: {
            const tokens = panel.customContext ? Number(contextValue.text) : panel.contextPresets[panel.contextIndex]
            const layers = panel.limitedGpu ? gpuLimit.text
                : (panel.vulkan && panel.placementIndex === 1 ? "auto" : "")
            panel.settings.runLocalAi(panel.modelFile, prompt.text, panel.vulkan, tokens,
                                      panel.cacheFormats[panel.cacheIndex], layers)
        }
    }
    FormCard.FormButtonDelegate {
        objectName: "cancelLocalAi"
        text: i18n("Cancel generation")
        visible: panel.session.busy
        onClicked: panel.session.cancel()
    }
    SettingsNote {
        visible: text.length > 0
        text: panel.session.message
    }
    SettingsNote {
        visible: panel.timings.cpu !== undefined || panel.timings.vulkan !== undefined
        text: i18n("Completed runs with matching model, prompt, context and cache settings")
    }
    SettingsNote {
        objectName: "localAiCpuTiming"
        text: panel.timings.cpu ? panel.timingText(i18n("CPU"), panel.timings.cpu) : ""
        visible: text.length > 0
    }
    SettingsNote {
        objectName: "localAiVulkanTiming"
        text: {
            const timing = panel.timings.vulkan
            if (!timing)
                return ""
            const processor = timing.layers === "auto" ? i18n("Adreno Vulkan (automatic layers)")
                : timing.layers === "" || timing.layers === "all" ? i18n("Adreno Vulkan (all layers)")
                : i18n("Adreno Vulkan (layer limit %1)", timing.layers)
            // The server reports a requested layer policy, not proof of
            // which processor actually executed each model layer.
            return panel.timingText(i18n("Requested preference") + " · " + processor, timing)
        }
        visible: text.length > 0
    }
    Controls.TextArea {
        objectName: "localAiAnswer"
        Accessible.name: i18n("Answer")
        Layout.fillWidth: true
        Layout.margins: Kirigami.Units.largeSpacing
        visible: text.length > 0
        text: panel.session.answer
        textFormat: TextEdit.PlainText
        wrapMode: TextEdit.Wrap
        readOnly: true
        selectByMouse: true
    }
}
