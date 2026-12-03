// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
ColumnLayout {
    id: fields
    spacing: 0
    Repeater {
        model: backend.guide.parameters || []
        delegate: ColumnLayout {
            id: fieldRow
            required property var modelData
            readonly property string selectedValue: backend.draftValues[modelData.key] || ""
            readonly property bool deviceChoice: ["interface", "usb_device", "input_device"].includes(modelData.kind)
            readonly property bool clockTime: modelData.kind === "clock_time"
            visible: !(clockTime && backend.guide.id === "charge.night-schedule" && backend.draftValues.mode === "off")
            Layout.fillWidth: true
            spacing: 0
            Loader {
                Layout.fillWidth: true
                sourceComponent: fieldRow.modelData.slider ? sliderField
                    : fieldRow.modelData.choices.length > 0
                    ? (!fieldRow.deviceChoice && fieldRow.modelData.choices.length <= 3 ? radioField : choiceField)
                    : fieldRow.modelData.kind === "color" ? colorField
                    : fieldRow.modelData.kind === "path" ? fileField
                    : fieldRow.modelData.kind === "directory" ? folderField
                    : fieldRow.deviceChoice ? missingDevice
                    : fieldRow.modelData.integer ? integerField : textField
                Component {
                    id: sliderField
                    ColumnLayout {
                        objectName: "parameter_" + fieldRow.modelData.key
                        SliderField {
                            parameter: fieldRow.modelData
                            draft: fieldRow.selectedValue
                            onEdited: value => backend.setDraft(fieldRow.modelData.key, value)
                        }
                    }
                }
                Component {
                    id: radioField
                    ColumnLayout {
                        objectName: "parameter_" + fieldRow.modelData.key
                        Layout.fillWidth: true
                        spacing: 0
                        Accessible.name: fieldRow.modelData.title
                        SafeText { text: fieldRow.modelData.title }
                        Controls.ButtonGroup { id: options }
                        Repeater {
                            model: fieldRow.modelData.choices
                            delegate: FormCard.FormRadioDelegate {
                                required property var modelData
                                Layout.fillWidth: true
                                text: modelData.title
                                description: modelData.description || ""
                                Accessible.name: text
                                Accessible.description: description
                                Controls.ButtonGroup.group: options
                                checked: fieldRow.selectedValue === modelData.value
                                onClicked: backend.setDraft(fieldRow.modelData.key, modelData.value)
                            }
                        }
                    }
                }
                Component {
                    id: missingDevice
                    SafeText {
                        objectName: "parameter_" + fieldRow.modelData.key
                        text: fieldRow.modelData.title
                        description: i18n("No matching connected device was found. Refresh after connecting it.")
                    }
                }
                Component {
                    id: integerField
                    FormCard.FormSpinBoxDelegate {
                        objectName: "parameter_" + fieldRow.modelData.key
                        label: fieldRow.modelData.title
                        Accessible.name: label
                        from: fieldRow.modelData.minimum
                        to: fieldRow.modelData.maximum
                        value: Number(fieldRow.selectedValue)
                        onValueModified: backend.setDraft(fieldRow.modelData.key, String(value))
                    }
                }
                Component {
                    id: choiceField
                    FormCard.FormComboBoxDelegate {
                        objectName: "parameter_" + fieldRow.modelData.key
                        text: fieldRow.modelData.title
                        Accessible.name: text
                        model: fieldRow.modelData.choices
                        textRole: "title"
                        valueRole: "value"
                        description: currentIndex >= 0 ? (model[currentIndex].description || "") : ""
                        displayMode: width < Kirigami.Units.gridUnit * 30 ? FormCard.FormComboBoxDelegate.Dialog : FormCard.FormComboBoxDelegate.ComboBox
                        currentIndex: {
                            for (let i = 0; i < model.length; ++i) if (model[i].value === fieldRow.selectedValue) return i
                            return -1
                        }
                        onActivated: index => backend.setDraft(fieldRow.modelData.key, model[index].value)
                    }
                }
                Component {
                    id: colorField
                    FormCard.FormColorDelegate {
                        objectName: "parameter_" + fieldRow.modelData.key
                        text: fieldRow.modelData.title
                        color: fieldRow.selectedValue
                        Accessible.name: text
                        onColorChanged: if (String(color).length === 7) backend.setDraft(fieldRow.modelData.key, String(color))
                    }
                }
                Component {
                    id: fileField
                    FormCard.FormFileDelegate {
                        objectName: "parameter_" + fieldRow.modelData.key
                        label: fieldRow.modelData.title
                        Accessible.name: label
                        fileMode: ["before", "after", "snapshot", "review"].includes(fieldRow.modelData.key) ? FileDialog.OpenFile : FileDialog.SaveFile
                        enabled: !backend.simulation
                        onSelectedFileChanged: if (selectedFile.toString().length) backend.setDraft(fieldRow.modelData.key, backend.settings.localPath(selectedFile))
                    }
                }
                Component {
                    id: folderField
                    FormCard.FormFolderDelegate {
                        objectName: "parameter_" + fieldRow.modelData.key
                        label: fieldRow.modelData.title
                        Accessible.name: label
                        enabled: !backend.simulation
                        onSelectedFolderChanged: if (selectedFolder.toString().length) backend.setDraft(fieldRow.modelData.key, backend.settings.localPath(selectedFolder))
                    }
                }
                Component {
                    id: textField
                    FormCard.FormTextFieldDelegate {
                        objectName: "parameter_" + fieldRow.modelData.key
                        label: fieldRow.modelData.title
                        Accessible.name: label
                        text: fieldRow.selectedValue
                        maximumLength: fieldRow.clockTime ? 5 : 4096
                        onTextEdited: backend.setDraft(fieldRow.modelData.key, text)
                    }
                }
            }
            FormCard.FormSectionText {
                visible: !fieldRow.modelData.slider && !(fieldRow.deviceChoice && !fieldRow.modelData.choices.length) && text.length > 0
                text: fieldRow.modelData.description || ""
                textFormat: Text.PlainText
                Layout.topMargin: 0
            }
            SafeText {
                visible: fieldRow.modelData.kind === "path" || fieldRow.modelData.kind === "directory"
                text: i18n("Requested path")
                description: fieldRow.selectedValue.length ? fieldRow.selectedValue : i18n("No location selected")
            }
        }
    }
}
