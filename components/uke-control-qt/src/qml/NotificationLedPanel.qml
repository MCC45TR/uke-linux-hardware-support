// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

TileGrid {
    id: panel
    required property var settings
    required property bool readOnly
    readonly property var reading: settings.notificationLed
    readonly property var rule: reading.rule ?? ({})
    readonly property bool editable: !readOnly && !reading.ruleBusy && rule.enabled !== undefined
    readonly property var patterns: ["steady", "blink", "breathe"]
    readonly property var colors: ["accent", "#3584e4", "#26a269", "#ffbe6f", "#c061cb", "#ed333b", "#ffffff"]
    minimumTileWidth: Kirigami.Units.gridUnit * 25
    Component.onCompleted: settings.loadLedRule()

    function save(change) {
        if (!editable) return
        settings.saveLedRule(change.enabled ?? rule.enabled, change.pattern ?? rule.pattern,
                             change.color ?? rule.color, change.level ?? rule.level,
                             change.seconds ?? rule.seconds)
    }

    component Choice: FormCard.FormComboBoxDelegate {
        visible: panel.rule.enabled === true
        enabled: panel.editable && panel.reading.available
        displayMode: width < Kirigami.Units.gridUnit * 30
            ? FormCard.FormComboBoxDelegate.Dialog : FormCard.FormComboBoxDelegate.ComboBox
    }

    SettingsSection {
        heading: i18n("Desktop notifications")
        FormCard.FormSwitchDelegate {
            objectName: "notificationLightSwitch"
            text: i18n("Light for notifications")
            description: i18n("Light up for GNOME and Plasma notifications, even when banners are hidden.")
            checked: panel.rule.enabled === true
            enabled: panel.editable && (panel.reading.available || checked)
            onCheckedChanged: {
                if (panel.editable && (panel.reading.available || !checked) && checked !== panel.rule.enabled)
                    panel.save({enabled: checked})
            }
        }
        Choice {
            objectName: "notificationPattern"
            text: i18n("Light pattern")
            model: [i18n("Steady"), i18n("Blink"), i18n("Breathe")]
            currentIndex: panel.patterns.indexOf(panel.rule.pattern)
            onActivated: index => panel.save({pattern: panel.patterns[index]})
        }
        Choice {
            objectName: "notificationColour"
            text: i18n("Light colour")
            readonly property int preset: panel.colors.indexOf(panel.rule.color)
            model: [i18n("Desktop accent"), i18n("Blue"), i18n("Green"), i18n("Amber"),
                    i18n("Purple"), i18n("Red"), i18n("White")].concat(preset < 0 ? [panel.rule.color || ""] : [])
            currentIndex: preset < 0 ? panel.colors.length : preset
            onActivated: index => { if (index < panel.colors.length) panel.save({color: panel.colors[index]}) }
        }
        Choice {
            objectName: "notificationBrightness"
            text: i18n("Brightness level")
            model: ["1 / 8", "2 / 8", "3 / 8", "4 / 8", "5 / 8", "6 / 8", "7 / 8", "8 / 8"]
            currentIndex: (panel.rule.level ?? 4) - 1
            onActivated: index => panel.save({level: index + 1})
        }
        Choice {
            objectName: "notificationDuration"
            text: i18n("Duration (seconds)")
            model: ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"]
            currentIndex: (panel.rule.seconds ?? 3) - 1
            onActivated: index => panel.save({seconds: index + 1})
        }
        FormCard.FormButtonDelegate {
            objectName: "previewNotification"
            text: i18n("Preview notification light")
            visible: panel.rule.enabled === true
            enabled: panel.editable && panel.reading.available && !panel.reading.testing
            onClicked: panel.settings.previewLedRule()
        }
        SettingsNote {
            visible: text.length > 0
            text: panel.reading.ruleError || ""
        }
    }

    SettingsSection {
        heading: i18n("Automatic light rules")
        FormCard.FormSwitchDelegate {
            text: i18n("Blue light during camera use")
            checked: panel.reading.camera
            enabled: false
            description: panel.reading.camera ? i18n("Managed by the camera driver.") : i18n("The camera driver has not reported an indicator.")
        }
        FormCard.FormSwitchDelegate {
            text: i18n("Light when the battery is low")
            checked: panel.reading.battery
            enabled: false
            description: i18n("The battery warning light is managed by the kernel.")
        }
    }

    SettingsSection {
        heading: i18n("Light test")
        FormCard.FormButtonDelegate {
            objectName: "openLedWheel"
            text: i18n("Choose a colour")
            description: i18n("Drag on the wheel to try the colour on the tablet.")
            enabled: panel.reading.available && !panel.readOnly
            onClicked: picker.open()
        }
        SettingsNote {
            visible: text.length > 0
            text: panel.reading.error || (panel.reading.available || panel.settings.busy ? "" : i18n("The notification light is unavailable."))
        }
    }

    readonly property FormCard.FormCardDialog picker: FormCard.FormCardDialog {
        parent: Controls.Overlay.overlay
        title: i18n("Test notification light")
        width: Math.min(parent.width - Kirigami.Units.largeSpacing * 2, Kirigami.Units.gridUnit * 28)
        standardButtons: Controls.Dialog.Close
        onOpened: preview.start()
        onClosed: { preview.stop(); panel.settings.stopLedPreview() }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            spacing: Kirigami.Units.mediumSpacing
            ColorWheel {
                id: wheel
                Layout.fillWidth: true
                onColorChanged: if (panel.picker.opened && !preview.running) preview.start()
            }
            Controls.Label { text: i18n("Brightness level") }
            Controls.Slider {
                id: strength
                Layout.fillWidth: true
                Layout.minimumHeight: Kirigami.Units.gridUnit * 2
                from: 1
                to: 100
                stepSize: 1
                value: 25
                Accessible.name: i18n("Brightness level")
                onMoved: if (!preview.running) preview.start()
            }
            Controls.Button {
                Layout.fillWidth: true
                visible: panel.rule.enabled === true
                enabled: panel.editable && wheel.color.toString() !== "#000000"
                text: i18n("Use this colour for notifications")
                onClicked: {
                    panel.save({color: wheel.color.toString()})
                    panel.picker.close()
                }
            }
            SettingsNote {
                visible: panel.reading.error.length > 0
                text: panel.reading.error
            }
            Timer {
                id: preview
                interval: 85
                onTriggered: panel.settings.previewLed(wheel.color, Math.round(strength.value))
            }
        }
    }
}
