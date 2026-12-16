// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC
import org.kde.kirigami as Kirigami
import org.kde.ki18n
import org.kde.plasma.components as PC

ColumnLayout {
    id: view
    required property var control
    signal launched()
    spacing: 0
    readonly property int gap: Kirigami.Units.largeSpacing
    readonly property int targetSize: Kirigami.Units.gridUnit * 2
    readonly property bool hasPolicy: control.panel.tablet_rotation_supported === true
    readonly property bool rotateKnown: typeof control.panel.rotation === "boolean"
    readonly property bool automaticKnown: typeof control.panel.automatic_brightness === "boolean"
    function launch(topic: string) {
        if (control.open(topic)) launched()
    }
    KLocalizedQmlContext {
        id: tr
        translationDomain: "plasma_applet_org.senemos.uke.controls"
    }

    RowLayout {
        Layout.fillWidth: true
        Layout.margins: view.gap
        PC.ItemDelegate {
            objectName: "charging"
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.minimumHeight: view.targetSize
            icon.name: view.control.batteryState === 1 ? "battery-charging" : "battery"
            readonly property string percent: view.control.percentage < 0
                ? tr.i18n("Battery") : tr.i18n("%1%", view.control.percentage)
            readonly property string status: {
                switch (view.control.batteryState) {
                case 1: return tr.i18n("Charging")
                case 2: return tr.i18n("On battery")
                case 4: return tr.i18n("Fully charged")
                default: return tr.i18n("Battery and charging")
                }
            }
            text: view.control.percentage < 0 ? tr.i18n("Battery and charging") : tr.i18n("%1 · %2", percent, status)
            font.weight: Font.DemiBold
            Accessible.description: tr.i18n("Open charging settings")
            onClicked: view.launch("charging")
        }
        PC.ToolButton {
            objectName: "refresh"
            icon.name: "view-refresh"
            text: tr.i18n("Refresh")
            display: QQC.AbstractButton.IconOnly
            Accessible.name: text
            QQC.ToolTip.text: text
            QQC.ToolTip.visible: hovered
            enabled: !view.control.displayBusy && !view.control.torchBusy
            onClicked: view.control.refresh()
        }
        PC.ToolButton {
            objectName: "more"
            icon.name: "application-menu"
            text: tr.i18n("More settings")
            Accessible.name: text
            display: QQC.AbstractButton.IconOnly
            QQC.ToolTip.text: text
            QQC.ToolTip.visible: hovered && !more.visible
            onClicked: more.open()
            PC.Menu {
                id: more
                PC.MenuItem { text: tr.i18n("Display"); icon.name: "video-display"; onClicked: view.launch("display") }
                PC.MenuItem { text: tr.i18n("USB"); icon.name: "drive-removable-media-usb"; onClicked: view.launch("usb") }
                PC.MenuItem { text: tr.i18n("Notification light"); icon.name: "preferences-desktop-color"; onClicked: view.launch("led") }
            }
        }
    }
    Kirigami.Separator { Layout.fillWidth: true }
    PC.ScrollView {
        id: scroll
        Layout.fillWidth: true
        Layout.fillHeight: true
        Layout.minimumHeight: 0
        contentWidth: availableWidth
        QQC.ScrollBar.horizontal.policy: QQC.ScrollBar.AlwaysOff
        ColumnLayout {
            width: scroll.availableWidth
            spacing: Kirigami.Units.smallSpacing
            Kirigami.InlineMessage {
                objectName: "error"
                Layout.fillWidth: true
                Layout.margins: view.gap
                visible: view.control.failed
                type: Kirigami.MessageType.Error
                text: tr.i18n("Some controls did not respond. Refresh to try again.")
            }
            RowLayout {
                Layout.fillWidth: true
                Layout.topMargin: view.gap
                Layout.leftMargin: view.gap
                Layout.rightMargin: view.gap
                Kirigami.Icon { source: "brightness-high"; implicitWidth: Kirigami.Units.iconSizes.smallMedium; implicitHeight: implicitWidth }
                PC.Label {
                    text: tr.i18n("Screen brightness")
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                }
                PC.Label {
                    text: slider.enabled ? tr.i18n("%1%", Math.round(slider.value)) : tr.i18n("Unavailable")
                }
            }
            PC.Slider {
                id: slider
                objectName: "brightness"
                Accessible.name: tr.i18n("Screen brightness")
                Layout.fillWidth: true
                Layout.leftMargin: view.gap
                Layout.rightMargin: view.gap
                Layout.minimumHeight: view.targetSize
                enabled: view.control.brightness >= 0
                from: 1
                to: 100
                stepSize: 1
                value: Math.max(1, view.control.brightness)
                onMoved: if (!pressed && enabled) view.control.setBrightness(Math.round(value))
                onPressedChanged: if (!pressed && enabled && Math.round(value) !== view.control.brightness)
                    view.control.setBrightness(Math.round(value))
            }
            PC.SwitchDelegate {
                objectName: "automatic"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.minimumHeight: view.targetSize
                text: tr.i18n("Automatic brightness")
                icon.name: "brightness-high"
                enabled: view.automaticKnown && !view.control.displayBusy
                checked: view.control.panel.automatic_brightness === true
                onToggled: view.control.preference("desktop.brightness", checked ? "on" : "off")
            }
            GridLayout {
                id: orientation
                columns: width >= caption.implicitWidth + rotationMode.implicitWidth + columnSpacing ? 2 : 1
                Layout.fillWidth: true
                Layout.margins: view.gap
                PC.Label {
                    id: caption
                    Layout.fillWidth: true
                    text: tr.i18n("Automatic rotation")
                    wrapMode: Text.Wrap
                }
                PC.ComboBox {
                    id: rotationMode
                    // Measure the longest choice independently of the allocated width.
                    TextMetrics {
                        id: policyText
                        font: rotationMode.font
                        text: tr.i18n("Only in tablet mode")
                    }
                    implicitWidth: Math.ceil(policyText.advanceWidth) + leftPadding + rightPadding
                    objectName: "rotation"
                    Layout.fillWidth: orientation.columns === 1
                    Layout.minimumWidth: 0
                    Layout.minimumHeight: view.targetSize
                    Accessible.name: caption.text
                    readonly property var choices: view.hasPolicy ? ["on", "tablet", "off"] : ["on", "off"]
                    readonly property int reported: !view.rotateKnown ? -1 : view.hasPolicy
                        ? ["always", "inTabletMode", "never"].indexOf(view.control.panel.rotation_policy)
                        : view.control.panel.rotation ? 0 : 1
                    model: view.hasPolicy ? [tr.i18n("Always"), tr.i18n("Only in tablet mode"), tr.i18n("Never")]
                                          : [tr.i18n("Always"), tr.i18n("Never")]
                    currentIndex: reported
                    displayText: reported >= 0 ? model[reported] : view.control.displayBusy ? tr.i18n("Reading…") : tr.i18n("Unavailable")
                    enabled: reported >= 0 && !view.control.displayBusy
                    onActivated: index => {
                        if (enabled && choices[index] && index !== reported)
                            view.control.preference("desktop.rotation", choices[index])
                    }
                }
            }
            Kirigami.Separator { Layout.fillWidth: true }
            PC.SwitchDelegate {
                objectName: "torch"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.minimumHeight: view.targetSize
                text: tr.i18n("Flashlight")
                icon.name: checked ? "flashlight-on" : "flashlight-off"
                enabled: view.control.torch.available === true && !view.control.torchBusy
                checked: view.control.torch.on === true
                onToggled: view.control.flashlight(checked ? 1 : 0)
            }
            RowLayout {
                Layout.fillWidth: true
                Layout.margins: view.gap
                visible: view.control.torch.on === true && view.control.torch.step === 50
                enabled: !view.control.torchBusy
                Repeater {
                    model: [50, 100]
                    PC.Button {
                        required property int modelData
                        objectName: "level" + modelData
                        Layout.fillWidth: true
                        Layout.minimumHeight: view.targetSize
                        text: modelData === 50 ? tr.i18n("Low") : tr.i18n("High")
                        checked: view.control.torch.level === modelData
                        onClicked: if (view.control.torch.level !== modelData) view.control.flashlight(modelData)
                    }
                }
            }
            PC.Label {
                Layout.leftMargin: view.gap
                Layout.bottomMargin: view.gap
                visible: view.control.lid >= 0
                text: view.control.lid === 1 ? tr.i18n("Cover closed") : tr.i18n("Cover open")
                font: Kirigami.Theme.smallFont
            }
        }
    }
    Kirigami.Separator { Layout.fillWidth: true }
    PC.Button {
        objectName: "openControl"
        Layout.fillWidth: true
        Layout.minimumHeight: view.targetSize
        Layout.margins: view.gap
        icon.name: "org.uke.ControlQt"
        text: tr.i18n("Open Uke Control")
        onClicked: view.launch("")
    }
}
