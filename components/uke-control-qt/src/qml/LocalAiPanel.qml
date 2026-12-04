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
    property url modelFile
    property int processorIndex: 0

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
        enabled: panel.ready && panel.modelFile.toString().length > 0 && prompt.text.trim().length > 0
        onClicked: panel.settings.runLocalAi(panel.modelFile, prompt.text, processor.currentIndex === 1)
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
