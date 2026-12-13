// SPDX-License-Identifier: MIT
import QtQuick
import org.kde.kirigamiaddons.formcard as FormCard

SettingsSection {
    id: panel
    objectName: "sharedBootSettings"
    required property var controller
    required property bool readOnly
    readonly property var preferences: controller.preferences
    readonly property var targets: [
        { title: i18n("Fedora"), value: "fedora" },
        { title: i18n("Android"), value: "android" }
    ]
    readonly property bool editable: !readOnly && !controller.busy
    property string mode: "menu"
    property string preferred: "fedora"
    property string closed: "android"
    property bool remember: false
    readonly property int seconds: Number(waitTime.text)
    readonly property bool edited: mode !== preferences.mode || preferred !== preferences.preferred ||
                                   closed !== preferences.closed || remember !== preferences.remember ||
                                   seconds !== preferences.timeout
    visible: preferences.mode !== undefined
    heading: i18n("Android and Fedora startup")

    function resetDraft() {
        if (preferences.mode === undefined)
            return
        mode = preferences.mode
        preferred = preferences.preferred
        closed = preferences.closed
        remember = preferences.remember
        waitTime.text = String(preferences.timeout)
    }
    onPreferencesChanged: resetDraft()
    Component.onCompleted: resetDraft()

    FormCard.FormComboBoxDelegate {
        text: i18n("Startup selection")
        textRole: "title"
        model: [{ title: i18n("Show boot menu"), value: "menu" },
                { title: i18n("Use magnetic cover without showing a menu"), value: "cover" }]
        currentIndex: panel.mode === "cover" ? 1 : 0
        enabled: panel.editable
        onActivated: index => panel.mode = model[index].value
    }
    FormCard.FormComboBoxDelegate {
        text: i18n("Default operating system")
        textRole: "title"
        model: panel.targets
        currentIndex: panel.preferred === "android" ? 1 : 0
        enabled: panel.editable
        onActivated: index => panel.preferred = model[index].value
    }
    FormCard.FormTextFieldDelegate {
        id: waitTime
        label: i18n("Menu wait in seconds")
        placeholderText: i18n("0–60")
        inputMethodHints: Qt.ImhDigitsOnly
        validator: IntValidator { bottom: 0; top: 60 }
        visible: panel.mode === "menu"
        enabled: panel.editable
    }
    FormCard.FormSwitchDelegate {
        text: i18n("Remember the last successful boot")
        checked: panel.remember
        visible: panel.mode === "menu"
        enabled: panel.editable
        onToggled: panel.remember = checked
    }
    FormCard.FormComboBoxDelegate {
        text: i18n("When the cover is closed")
        textRole: "title"
        model: panel.targets
        currentIndex: panel.closed === "android" ? 1 : 0
        visible: panel.mode === "cover"
        enabled: panel.editable
        onActivated: index => panel.closed = model[index].value
    }
    SafeText {
        visible: panel.mode === "cover"
        text: panel.closed === "android" ? i18n("An open cover starts Fedora.") : i18n("An open cover starts Android.")
    }
    FormCard.FormButtonDelegate {
        objectName: "applySharedBootSettings"
        text: i18n("Apply boot settings")
        icon.name: themeIcons.names["dialog-ok"]
        enabled: panel.editable && panel.edited && /^(0|[1-9]|[1-5][0-9]|60)$/.test(waitTime.text)
        onClicked: panel.controller.apply(panel.mode, panel.preferred, panel.seconds, panel.remember, panel.closed)
    }
    SafeText {
        visible: panel.controller.message.length > 0
        text: panel.controller.message
    }
}
