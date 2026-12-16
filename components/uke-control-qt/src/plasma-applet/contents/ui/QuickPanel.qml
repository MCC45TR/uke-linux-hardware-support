// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC
import org.kde.kirigami as Kirigami
import org.kde.ki18n
import org.kde.plasma.components as PC

PC.ScrollView {
    id: view
    required property var control
    readonly property bool hasPolicy: control.panel.tablet_rotation_supported === true
    readonly property string policy: control.panel.rotation_policy ?? ""
    readonly property bool tabletOnly: hasPolicy && policy === "inTabletMode"
    readonly property bool automatic: hasPolicy ? tabletOnly || policy === "always" : control.panel.rotation === true
    property bool rememberTablet: false
    readonly property int gap: Kirigami.Units.largeSpacing
    readonly property int targetSize: Kirigami.Units.gridUnit * 2
    contentWidth: availableWidth
    QQC.ScrollBar.horizontal.policy: QQC.ScrollBar.AlwaysOff

    KLocalizedQmlContext {
        id: tr
        translationDomain: "plasma_applet_org.senemos.uke.controls"
    }
    component Symbol: Kirigami.Icon {
        implicitWidth: Kirigami.Units.iconSizes.smallMedium
        implicitHeight: implicitWidth
        Accessible.ignored: true
    }
    component Toggle: PC.SwitchDelegate {
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        Layout.minimumHeight: view.targetSize
    }
    ColumnLayout {
        width: view.availableWidth
        spacing: Kirigami.Units.smallSpacing
        Kirigami.InlineMessage {
            objectName: "error"
            Layout.fillWidth: true
            visible: view.control.failed
            type: Kirigami.MessageType.Error
            text: view.control.usbBlocked
                ? tr.i18n("Disconnect USB accessories and stop USB serial sessions first.")
                : tr.i18n("Could not confirm the change.")
        }
        ColumnLayout {
            Layout.fillWidth: true
            Layout.leftMargin: view.gap
            Layout.rightMargin: view.gap
            spacing: 0
            RowLayout {
                Layout.fillWidth: true
                Layout.minimumHeight: view.targetSize
                Symbol { source: "battery" }
                PC.Label {
                    Layout.fillWidth: true
                    text: tr.i18n("Charge limits")
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
                PC.ToolButton {
                    objectName: "apply"
                    visible: range.dirty
                    enabled: range.enabled && !range.first.pressed && !range.second.pressed
                    icon.name: "dialog-ok-apply"
                    text: tr.i18n("Apply charge limits")
                    display: QQC.AbstractButton.IconOnly
                    Accessible.name: text
                    QQC.ToolTip.text: text
                    QQC.ToolTip.visible: hovered
                    onClicked: view.control.setCharge(range.first.value, range.second.value)
                }
            }
            RowLayout {
                Layout.fillWidth: true
                PC.Label {
                    id: startLabel
                    text: tr.i18n("Start at %1", range.known ? tr.i18n("%1%", range.first.value) : "—")
                }
                Item { Layout.fillWidth: true }
                PC.Label {
                    id: stopLabel
                    text: tr.i18n("Stop at %1", range.known ? tr.i18n("%1%", range.second.value) : "—")
                }
            }
            PC.RangeSlider {
                id: range
                objectName: "limits"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.minimumHeight: view.targetSize
                readonly property var saved: view.control.charge
                readonly property bool known: saved.stop > 0 || (saved.unset === true && saved.admitted === true)
                readonly property bool dirty: known && (first.value !== saved.start || second.value !== saved.stop)
                enabled: known && saved.admitted === true && !view.control.applying
                Accessible.name: tr.i18n("Charge limits")
                Accessible.description: startLabel.text + ", " + stopLabel.text
                from: 50
                to: 100
                stepSize: 1
                snapMode: QQC.RangeSlider.SnapAlways
                function restore() {
                    setValues(saved.start || 70, saved.stop || 80)
                    first.handle.Accessible.name = startLabel.text
                    second.handle.Accessible.name = stopLabel.text
                }
                Component.onCompleted: restore()
                onSavedChanged: if (first.handle && second.handle) restore()
                first.onMoved: {
                    first.value = Math.min(95, second.value - 1, Math.round(first.value))
                    first.handle.Accessible.name = startLabel.text
                }
                second.onMoved: {
                    second.value = Math.max(55, first.value + 1, Math.round(second.value))
                    second.handle.Accessible.name = stopLabel.text
                }
            }
        }
        Kirigami.Separator { Layout.fillWidth: true }
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: view.gap
            Layout.rightMargin: view.gap
            Layout.topMargin: Kirigami.Units.smallSpacing
            Symbol { source: light.value > 0 ? "flashlight-on" : "flashlight-off" }
            PC.Label { text: tr.i18n("Flashlight"); font.weight: Font.DemiBold }
            Item { Layout.fillWidth: true }
            PC.Label {
                text: view.control.torch.available !== true ? "—" : light.value === 0
                    ? tr.i18n("Off") : light.value === 50 ? tr.i18n("Low") : tr.i18n("High")
            }
        }
        PC.Slider {
            id: light
            objectName: "torch"
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.minimumHeight: view.targetSize
            Layout.leftMargin: view.gap
            Layout.rightMargin: view.gap
            Accessible.name: tr.i18n("Flashlight")
            readonly property int reported: view.control.torch.on ? view.control.torch.level : 0
            enabled: view.control.torch.available === true && view.control.torch.step === 50 && !view.control.applying
            from: 0
            to: 100
            stepSize: 50
            snapMode: QQC.Slider.SnapAlways
            value: view.control.torch.on ? view.control.torch.level : 0
            function commit() {
                if (!pressed && enabled && value !== reported) view.control.flashlight(value)
            }
            onMoved: if (!pressed) commit()
            onPressedChanged: if (!pressed) Qt.callLater(commit)
        }
        Kirigami.Separator { Layout.fillWidth: true }
        RowLayout {
            Layout.fillWidth: true
            spacing: 0
            Toggle {
                id: rotationSwitch
                objectName: "rotation"
                text: tr.i18n("Automatic rotation")
                icon.name: "object-rotate-right"
                enabled: !view.control.displayBusy && typeof view.control.panel.rotation === "boolean"
                    && (!view.hasPolicy || ["always", "inTabletMode", "never"].includes(view.policy))
                checked: view.hasPolicy ? ["always", "inTabletMode"].includes(view.control.panel.rotation_policy) : view.control.panel.rotation === true
                onToggled: {
                    if (!checked) view.rememberTablet = view.tabletOnly
                    view.control.preference("desktop.rotation",
                        !checked ? "off" : view.hasPolicy && view.rememberTablet ? "tablet" : "on")
                }
            }
            PC.CheckBox {
                objectName: "tablet"
                Layout.minimumHeight: view.targetSize
                Layout.rightMargin: Kirigami.Units.smallSpacing
                icon.name: "tablet"
                display: QQC.AbstractButton.IconOnly
                Accessible.name: tr.i18n("Only in tablet mode")
                QQC.ToolTip.text: Accessible.name
                QQC.ToolTip.visible: hovered || down
                visible: view.hasPolicy
                enabled: rotationSwitch.enabled && view.automatic
                checked: view.control.panel.rotation_policy === "inTabletMode" || (!view.automatic && view.rememberTablet)
                onToggled: view.control.preference("desktop.rotation", checked ? "tablet" : "on")
            }
        }
        Toggle {
            objectName: "automatic"
            text: tr.i18n("Automatic brightness")
            icon.name: "brightness-high"
            enabled: !view.control.displayBusy && typeof view.control.panel.automatic_brightness === "boolean"
            checked: view.control.panel.automatic_brightness === true
            onToggled: view.control.preference("desktop.brightness", checked ? "on" : "off")
        }
        Toggle {
            objectName: "tone"
            text: tr.i18n("True Tone")
            icon.name: "preferences-desktop-color"
            QQC.ToolTip.text: tr.i18n("Adjust white balance to ambient light")
            QQC.ToolTip.visible: hovered
            enabled: !view.control.displayBusy && typeof view.control.panel.trueTone === "boolean"
            checked: view.control.panel.trueTone === true
            onToggled: view.control.setTrueTone(checked)
        }
        Toggle {
            objectName: "usb"
            text: tr.i18n("USB data")
            icon.name: "drive-removable-media-usb"
            QQC.ToolTip.text: tr.i18n("When off, USB only charges the tablet.")
            QQC.ToolTip.visible: hovered
            enabled: view.control.usb >= 0 && !view.control.applying
            checked: view.control.usb === 1
            onToggled: view.control.setUsb(checked)
        }
        Kirigami.Separator {
            Layout.fillWidth: true
            visible: keyboard.visible || pen.visible
        }
        RowLayout {
            id: keyboard
            objectName: "keyboard"
            visible: view.control.keyboard
            Layout.margins: Kirigami.Units.smallSpacing
            Symbol { source: "input-keyboard" }
            PC.Label { text: tr.i18n("Pogo keyboard connected") }
        }
        RowLayout {
            id: pen
            objectName: "pen"
            visible: view.control.pen >= -1
            Layout.margins: Kirigami.Units.smallSpacing
            Symbol { source: "draw-freehand" }
            PC.Label { text: tr.i18n("Focus Pen connected") }
            Item { Layout.fillWidth: true }
            PC.Label {
                objectName: "penLevel"
                visible: view.control.pen >= 0
                text: tr.i18n("%1%", view.control.pen)
            }
        }
    }
}
