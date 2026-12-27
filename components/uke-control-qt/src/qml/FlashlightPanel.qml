// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

SettingsSection {
    id: panel
    required property var settings
    readonly property var torch: settings.flashlight
    readonly property bool supported: torch.step === 5 || torch.step === 50
    readonly property bool available: torch.available && !torch.pending && !settings.busy && !backend.readOnly && !backend.simulation
    function toggleFlashlight() {
        if (available)
            settings.setFlashlight(!torch.on)
    }

    FormCard.FormSwitchDelegate {
        objectName: "flashlightSwitch"
        text: i18n("Flashlight")
        checked: panel.torch.on
        enabled: panel.available
        onToggled: panel.settings.setFlashlight(checked)
        Accessible.onPressAction: panel.toggleFlashlight()
        Accessible.onToggleAction: panel.toggleFlashlight()
    }

    ColumnLayout {
        Layout.fillWidth: true
        Layout.margins: Kirigami.Units.largeSpacing
        spacing: Kirigami.Units.smallSpacing

        RowLayout {
            Layout.fillWidth: true
            Controls.Label {
                Layout.fillWidth: true
                text: i18n("Brightness level")
                wrapMode: Text.Wrap
            }
            Controls.Label {
                id: reading
                objectName: "flashlightReading"
                text: panel.supported && panel.torch.level > 0
                    ? i18n("%1 / %2 · %3%", Math.round(level.value / level.stepSize), 100 / level.stepSize, Math.round(level.value))
                    : i18n("Not reported")
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Controls.Button {
                objectName: "flashlightLower"
                icon.name: "list-remove"
                text: i18n("Decrease flashlight brightness")
                display: Controls.AbstractButton.IconOnly
                enabled: level.enabled && !level.pressed && panel.torch.level > level.from
                onClicked: panel.settings.setFlashlightBrightness(panel.torch.level - level.stepSize)
            }
            Controls.Slider {
                id: level
                Layout.minimumWidth: 0
                objectName: "flashlightLevel"
                Layout.fillWidth: true
                Layout.minimumHeight: Kirigami.Units.gridUnit * 2
                enabled: panel.available && panel.supported
                from: panel.supported ? panel.torch.step : 50
                to: 100
                stepSize: from
                snapMode: Controls.Slider.SnapAlways
                value: panel.torch.level || from
                Accessible.name: i18n("Brightness level")
                Accessible.description: reading.text
                onPressedChanged: if (!pressed && enabled && value !== panel.torch.level)
                    panel.settings.setFlashlightBrightness(Math.round(value))
                onMoved: if (!pressed && enabled)
                    panel.settings.setFlashlightBrightness(Math.round(value))
            }
            Controls.Button {
                objectName: "flashlightHigher"
                icon.name: "list-add"
                text: i18n("Increase flashlight brightness")
                display: Controls.AbstractButton.IconOnly
                enabled: level.enabled && !level.pressed && panel.torch.level > 0 && panel.torch.level < level.to
                onClicked: panel.settings.setFlashlightBrightness(panel.torch.level + level.stepSize)
            }
        }
    }

    SettingsNote {
        text: panel.torch.error || (panel.settings.busy ? i18n("Reading…") :
              panel.torch.available && panel.torch.step ? i18n("Switching brightness turns the flashlight on. Step size: %1%.", panel.torch.step) :
              i18n("Flashlight status is currently unavailable."))
    }
}
