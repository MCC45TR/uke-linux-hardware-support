// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Layouts
import org.kde.kirigamiaddons.formcard as FormCard
SettingsSection {
    required property var topicPage
    Layout.fillWidth: true
    property bool lockedOnly: false
    heading: lockedOnly ? i18n("USB access while locked") : i18n("USB data role")
    id: usbPanel
    readonly property var protection: backend.settings.usbProtection
    readonly property bool canEdit: !backend.readOnly && protection.known && !protection.busy
    Component.onCompleted: backend.settings.loadUsbProtection()
    SettingsNote {
        visible: !usbPanel.protection.known && !usbPanel.protection.error
        text: usbPanel.protection.busy ? i18n("Reading…") : i18n("USB protection status is unavailable.")
    }
    SettingsNote {
        visible: usbPanel.lockedOnly && usbPanel.protection.chargeOnly === true
        text: i18n("Charge only blocks USB data even when unlocked.")
    }
    FormCard.FormSwitchDelegate {
        visible: usbPanel.lockedOnly && usbPanel.protection.known
        objectName: "usbProtectLocked"
        text: i18n("Block new USB devices while locked")
        description: i18n("Keep connected accessories working. USB serial access pauses while locked. Reconnect new accessories after unlocking.")
        checked: usbPanel.protection.locked === true
        enabled: usbPanel.canEdit && !usbPanel.protection.chargeOnly
        onToggled: {
            if (enabled && visible && checked !== usbPanel.protection.locked)
                backend.settings.setUsbProtection(checked, false)
            checked = Qt.binding(() => usbPanel.protection.locked === true)
        }
    }
    FormCard.FormSwitchDelegate {
        visible: !usbPanel.lockedOnly && usbPanel.protection.known
        objectName: "usbChargeOnly"
        text: i18n("Charge only")
        description: i18n("Block USB data even when unlocked. Disconnect accessories first. Charging and power negotiation stay enabled.")
        checked: usbPanel.protection.chargeOnly === true
        enabled: usbPanel.canEdit
        onToggled: {
            if (enabled && visible && checked !== usbPanel.protection.chargeOnly)
                backend.settings.setUsbProtection(usbPanel.protection.locked, checked)
            checked = Qt.binding(() => usbPanel.protection.chargeOnly === true)
        }
    }
    SettingsNote {
        visible: !!usbPanel.protection.error
        text: usbPanel.protection.error || ""
    }
    SafeText {
        visible: !usbPanel.lockedOnly
        text: backend.settings.usbPolicy.known && backend.settings.usbPolicy.automatic ? i18n("Automatic handling is active") : i18n("Automatic handling has not been verified")
        description: backend.settings.usbPolicy.message
    }
    FormCard.FormButtonDelegate {
        visible: !usbPanel.lockedOnly
        objectName: "usbAutomatic"
        text: i18n("Check current USB connection")
        description: i18n("Read the current role and connection status.")
        icon.name: themeIcons.names["view-refresh"]
        enabled: !backend.settings.busy
        onClicked: { backend.settings.loadUsbProtection(); backend.settings.refresh() }
    }
    FormCard.FormButtonDelegate {
        visible: !usbPanel.lockedOnly
        objectName: "usbRequestRole"
        text: i18n("Request Host or Device")
        description: i18n("A one-time role request. Active dock storage, Ethernet and displays can prevent a change.")
        icon.name: themeIcons.names["configure"]
        enabled: !backend.readOnly && !usbPanel.protection.chargeOnly
        onClicked: topicPage.edit("usb.role")
    }
}
