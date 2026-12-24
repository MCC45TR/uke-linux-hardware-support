// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

TileGrid {
    id: panel
    required property var settings
    property bool encryptionOnly: false
    readonly property var partitions: settings.linuxPartitions
    readonly property var rootVolume: partitions.find(part => part.root)
    readonly property var disk: settings.diskEncryption
    readonly property bool encrypted: !!rootVolume && !!rootVolume.encrypted
    readonly property bool available: !!rootVolume && !rootVolume.stale && disk.supported
                                      && (encrypted || rootVolume.filesystem === "ext4")
    property bool offered: false
    function offerSetup() {
        if (!encryptionOnly && !offered && disk.setup && available && !encrypted) {
            offered = true
            encryption.open()
        }
    }
    Component.onCompleted: Qt.callLater(offerSetup)
    onAvailableChanged: Qt.callLater(offerSetup)
    minimumTileWidth: Kirigami.Units.gridUnit * 24
    maximumColumns: 1

    SettingsSection {
        visible: !panel.encryptionOnly
        heading: i18n("Linux partitions")
        SafeText {
            visible: panel.partitions.length === 0
            text: panel.settings.busy ? i18n("Reading…") : i18n("No Linux partitions could be identified.")
        }
        SafeText {
            visible: panel.partitions.some(part => part.stale)
            text: i18n("Showing the last available reading.")
        }
        Repeater {
            model: panel.partitions
            delegate: SafeText {
                required property var modelData
                text: modelData.title
                description: [modelData.device, modelData.size, modelData.filesystem].filter(Boolean).join(" · ")
            }
        }
    }
    SettingsSection {
        visible: panel.encryptionOnly
        heading: i18n("Disk encryption")
        SafeText {
            text: !panel.rootVolume ? i18n("Root encryption status is unavailable.") :
                  panel.encrypted ? i18n("The running system uses LUKS.") :
                                    i18n("The running system has no reported LUKS layer.")
            description: panel.available ? i18n("After encryption, the tablet uses its hardware key at startup.")
                                         : i18n("Conversion requires a supported kernel and a verified ext4 Linux root.")
        }
        SafeText {
            visible: panel.disk.result.length > 0
            text: panel.disk.result
        }
        FormCard.FormButtonDelegate {
            objectName: "storageEncryption"
            text: panel.encrypted ? i18n("Decrypt") : i18n("Encrypt")
            enabled: panel.encryptionOnly && panel.available && !panel.disk.busy
            icon.name: themeIcons.names["security-high"]
            onClicked: encryption.open()
        }
    }
    readonly property FormCard.FormCardDialog encryption: FormCard.FormCardDialog {
        property bool removing: false
        parent: Controls.Overlay.overlay
        title: removing ? i18n("Decrypt Linux storage") : i18n("Encrypt Linux storage")
        width: Math.min(parent.width - Kirigami.Units.largeSpacing * 2, Kirigami.Units.gridUnit * 30)
        standardButtons: Controls.Dialog.Cancel
        onAboutToShow: removing = panel.encrypted
        onClosed: {
            password.clear()
            consent.checked = false
        }
        SafeText {
            text: panel.rootVolume ? panel.rootVolume.device : i18n("Running Linux system")
            description: encryption.removing
                ? i18n("Data will be stored without encryption. Attach a writable ext4 USB drive labeled UKE_RECOVERY for the LUKS header. Keep it safe.")
                : i18n("Confirm your login password to use it for disk recovery. Changing your login password later will not change the recovery password.")
        }
        SafeText {
            text: i18n("Save your work and keep power connected.")
            description: i18n("Conversion runs offline during restart. An interruption may require restoring your backup. An unlocked bootloader allows another OS on this tablet to request the hardware key.")
        }
        FormCard.FormTextFieldDelegate {
            id: password
            objectName: "rootPassword"
            label: encryption.removing ? i18n("Disk recovery password") : i18n("Login password")
            echoMode: TextInput.Password
            maximumLength: 512
            inputMethodHints: Qt.ImhHiddenText | Qt.ImhNoPredictiveText | Qt.ImhSensitiveData
            description: encryption.removing ? i18n("Disk recovery password") : i18n("At least 12 characters")
        }
        FormCard.FormCheckDelegate {
            id: consent
            objectName: "confirmRootBackup"
            text: i18n("I have a verified backup on another device.")
        }
        FormCard.FormButtonDelegate {
            objectName: "confirmRootConversion"
            text: encryption.removing ? i18n("Decrypt and restart") : i18n("Encrypt and restart")
            enabled: consent.checked && password.text.length >= (encryption.removing ? 6 : 12) && panel.available
                     && !panel.disk.busy && encryption.removing === panel.encrypted
            onClicked: {
                panel.settings.convertRoot(!encryption.removing, password.text, consent.checked)
                password.clear()
                encryption.close()
            }
        }
    }
}
