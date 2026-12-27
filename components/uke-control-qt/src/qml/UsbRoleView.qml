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
    Component.onCompleted: { backend.settings.loadUsbProtection(); if (!lockedOnly && !backend.readOnly) session?.refresh() }
    readonly property var session: backend.settings.usbSession || null
    readonly property var info: session?.state || ({})
    readonly property bool canShare: !lockedOnly && !!session && !backend.readOnly && !session.busy && !!info.attached && !!info.permitted && !protection.chargeOnly
    readonly property var modes: [
        {name: i18n("Stop sharing"), key: "charge"},
        {name: i18n("File transfer (MTP)"), key: "mtp"},
        {name: i18n("Photos and videos (PTP)"), key: "ptp"},
        {name: "ADB", key: "adb"}, {name: "MTP + ADB", key: "mtp+adb"},
        {name: "MTP + Serial", key: "mtp+serial"}, {name: "ADB + Serial", key: "serial+adb"},
        {name: "MTP + ADB + Serial", key: "mtp+serial+adb"},
        {name: i18n("USB serial"), key: "serial"},
        {name: "USB Ethernet", key: "ethernet"}, {name: "Ethernet + ADB", key: "ethernet+adb"},
        {name: "Ethernet + Serial", key: "ethernet+serial"},
        {name: "Ethernet + MTP + ADB", key: "mtp+ethernet+adb"},
        {name: i18n("Share internet"), key: "tether"},
        {name: "MIDI", key: "midi"}, {name: "USB Audio", key: "audio"},
        {name: "MIDI + Audio", key: "midi+audio"},
        {name: i18n("Webcam"), key: "webcam"}, {name: "Webcam + Audio", key: "audio+webcam"},
        {name: "HID", key: "hid"}, {name: "HID + ADB", key: "hid+adb"},
        {name: i18n("Read-only ISO"), key: "disk"}
    ]
    SettingsNote {
        visible: !usbPanel.lockedOnly && !!usbPanel.session
        text: usbPanel.session?.error || (usbPanel.session?.busy ? i18n("Checking USB access…") :
            !usbPanel.info.attached ? i18n("Connect the tablet to a computer and unlock it.") :
            usbPanel.info.adb_authenticated ? (usbPanel.info.adb_isolated === true
                ? i18n("ADB connected in an isolated shell.")
                : i18n("ADB connected. The computer can run commands as you.")) :
            i18n("Unlock once per connection. File access also requires your password once per cable."))
    }
    SettingsNote {
        objectName: "usbSpeed"
        readonly property string rate: ({"super-speed-plus":"10 Gbit/s", "super-speed":"5 Gbit/s",
            "high-speed":"480 Mbit/s", "full-speed":"12 Mbit/s"})[usbPanel.info.speed] || ""
        visible: usbPicker.visible && !!usbPanel.info.attached && !!rate
        text: rate ? i18n("USB link speed: %1", rate) : ""
    }
    FormCard.FormComboBoxDelegate {
        id: usbPicker
        objectName: "usbMode"
        visible: !usbPanel.lockedOnly && !!usbPanel.session
        text: i18n("USB connection")
        model: usbPanel.modes
        textRole: "name"
        currentIndex: usbPanel.modes.findIndex(m => m.key === usbPanel.info.mode)
        enabled: usbPanel.canShare
        onActivated: index => {
            usbPanel.session.request(["mode", model[index].key])
            currentIndex = Qt.binding(() => usbPanel.modes.findIndex(m => m.key === usbPanel.info.mode))
        }
    }
    FormCard.FormComboBoxDelegate {
        id: automatic
        objectName: "usbAutomaticProfile"
        visible: usbPicker.visible
        text: i18n("Start after connecting and unlocking")
        model: [{key:"charge", name:i18n("Ask me to choose")}].concat(usbPanel.modes.slice(1))
        textRole: "name"
        readonly property string saved: usbPanel.info.profile?.automatic || "charge"
        currentIndex: model.findIndex(m => m.key === saved)
        enabled: !backend.readOnly && !!usbPanel.info.profile && !usbPanel.session?.busy
        onActivated: index => {
            usbPanel.session.request(["auto",model[index].key])
            currentIndex = Qt.binding(() => automatic.model.findIndex(m => m.key === automatic.saved))
        }
    }
    SettingsNote {
        visible: automatic.visible && automatic.saved.split("+").includes("adb")
        text: (usbPanel.info.adb_isolated === true
                ? i18n("After the first unlock, trusted computers can use the isolated ADB shell.")
                : i18n("After the first unlock, trusted ADB computers can run commands as you."))
    }
    FormCard.FormSwitchDelegate {
        objectName: "usbContinue"
        visible: usbPicker.visible
        enabled: automatic.enabled
        text: i18n("Continue sharing when locked")
        description: i18n("Keep the current USB session active until you unplug. This also keeps ADB active if enabled.")
        checked: usbPanel.info.profile?.lock !== "pause"
        onToggled: {
            if (enabled) usbPanel.session.request(["lock",checked ? "continue" : "pause"])
            checked = Qt.binding(() => usbPanel.info.profile?.lock !== "pause")
        }
    }
    FormCard.FormSwitchDelegate {
        visible: usbPicker.visible
        objectName: "usbDebug"
        text: i18n("Wired ADB")
        description: (usbPanel.info.adb_isolated === true
                ? i18n("Each trusted computer has its own /sdcard folder. ADB cannot access your home folder or desktop session.")
                : i18n("A trusted computer can access your account, including files outside the shared folder."))
        enabled: usbPanel.canShare && usbPanel.info.mode !== "disk"
        checked: (usbPanel.info.mode || "").split("+").includes("adb")
        onToggled: {
            if (enabled) usbPanel.session.request(["adb", checked ? "on" : "off"])
            checked = Qt.binding(() => (usbPanel.info.mode || "").split("+").includes("adb"))
        }
    }
    FormCard.FormButtonDelegate {
        visible: usbPicker.visible && (usbPanel.info.trusted || []).length > 0
        text: i18n("Forget all trusted computers")
        enabled: !backend.readOnly && !usbPanel.session?.busy
        onClicked: usbPanel.session.request(["trusted","revoke","all"])
    }
    FormCard.FormComboBoxDelegate {
        id: computers
        visible: usbPicker.visible && (usbPanel.info.trusted || []).length > 0
        text: i18n("Trusted computers")
        model: usbPanel.info.trusted || []
        currentIndex: 0
        enabled: !backend.readOnly && !usbPanel.session?.busy
    }
    FormCard.FormButtonDelegate {
        visible: computers.visible
        enabled: computers.enabled && computers.currentIndex >= 0
        text: i18n("Forget selected computer")
        onClicked: usbPanel.session.request(["trusted","revoke",computers.model[computers.currentIndex]])
    }
    SettingsNote {
        visible: usbPicker.visible && !!usbPanel.info.video
        text: i18n("Choose the camera or screen explicitly.") + "\nukectl video usb-webcam uke_session " + (usbPanel.info.video || "") + " --screen"
    }
    FormCard.FormSwitchDelegate {
        id: home
        objectName: "usbHome"
        visible: usbPicker.visible
        enabled: automatic.enabled && usbPanel.info.mode === "charge"
        text: i18n("Share my home folder")
        description: i18n("MTP shares visible files and folders. Hidden items and links stay private.")
        checked: usbPanel.info.profile?.share === "~"
        onToggled: {
            if (enabled) usbPanel.session.request(["share", checked ? "~" : "USB"])
            checked = Qt.binding(() => usbPanel.info.profile?.share === "~")
        }
    }
    FormCard.FormTextFieldDelegate {
        id: folder
        objectName: "usbFolder"
        visible: usbPicker.visible && !home.checked
        label: i18n("Shared folder in your home directory")
        text: home.checked ? "USB" : (usbPanel.info.profile?.share || "USB")
        enabled: !backend.readOnly && usbPanel.info.mode === "charge" && !usbPanel.session?.busy
        onEditingFinished: if (visible && enabled && text !== usbPanel.info.profile?.share) usbPanel.session.request(["share",text])
    }
    FormCard.FormTextFieldDelegate {
        visible: usbPicker.visible
        label: i18n("ISO file in your home directory")
        text: usbPanel.info.profile?.image || ""
        enabled: folder.enabled
        onEditingFinished: if (enabled && text && text !== usbPanel.info.profile?.image) usbPanel.session.request(["image",text])
    }
    FormCard.FormButtonDelegate {
        visible: usbPicker.visible
        text: i18n("Refresh USB status")
        enabled: !usbPanel.session?.busy
        onClicked: usbPanel.session.refresh()
    }
    FormCard.FormButtonDelegate {
        visible: usbPicker.visible && !!usbPanel.info.restart
        enabled: usbPanel.canShare
        text: i18n("Review ADB restart request")
        description: usbPanel.info.restart || ""
        onClicked: usbPanel.session.request(["adb","restart",usbPanel.info.restart])
    }
    FormCard.FormButtonDelegate {
        visible: usbPicker.visible
        text: i18n("Use the saved profile")
        description: usbPanel.info.profile?.default || ""
        enabled: usbPanel.canShare
        onClicked: usbPanel.session.request(["mode","default"])
    }
    FormCard.FormButtonDelegate {
        visible: usbPicker.visible
        text: i18n("Save this profile as default")
        description: i18n("Connect the cable and choose the saved profile to start sharing.")
        enabled: usbPanel.canShare && usbPanel.info.mode !== usbPanel.info.profile?.default
        onClicked: usbPanel.session.request(["default",usbPanel.info.mode])
    }
    FormCard.FormTextFieldDelegate {
        id: custom
        visible: usbPicker.visible
        label: i18n("Custom USB profile")
        placeholderText: "mtp+adb+serial"
        enabled: usbPanel.canShare
        validator: RegularExpressionValidator { regularExpression: /[a-z]+(\+[a-z]+){0,3}/ }
        onAccepted: if (enabled && text) usbPanel.session.request(["mode",text])
    }
    FormCard.FormButtonDelegate {
        visible: custom.visible && !!custom.text
        text: i18n("Apply custom profile")
        enabled: usbPanel.canShare
        onClicked: usbPanel.session.request(["mode",custom.text])
    }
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
