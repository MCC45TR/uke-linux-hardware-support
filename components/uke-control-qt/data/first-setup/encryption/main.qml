// SPDX-License-Identifier: MIT
pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.plasmasetup
import org.kde.plasmasetup.components as PlasmaSetupComponents
import org.uke.FirstSetup 1.0

PlasmaSetupComponents.SetupModule {
    id: page

    readonly property int minimumLength: 12
    readonly property bool accountStrongEnough: validRecoveryPassword(AccountController.password, minimumLength)
    readonly property bool accountReuseAvailable: enrollment.requirements.recoveryMinimum === 6
        && validRecoveryPassword(AccountController.password, 6)
    readonly property bool useAccountPassword: accountStrongEnough || (accountReuseAvailable && reuse.checked)
    property bool requestFailed: false

    available: !AccountController.hasExistingUsers && enrollment.available
    nextEnabled: enrollment.pending || later.checked

    DiskEnrollment { id: enrollment }

    Connections {
        target: AccountController
        function onPasswordChanged() { page.resetChoice() }
        function onUsernameChanged() { page.resetChoice() }
    }

    function onPageActivated(): void {
        enrollment.refresh()
    }

    function requirementState(value): string {
        if (value === true)
            return i18nd("org.uke.plasmasetup.encryption", "Ready")
        if (value === false)
            return i18nd("org.uke.plasmasetup.encryption", "Not ready")
        return i18nd("org.uke.plasmasetup.encryption", "Unknown")
    }

    function validRecoveryPassword(password: string, minimum: int): bool {
        if (password.length < minimum || password.length > 511 || password.includes("\u0000"))
            return false
        try {
            // Match the enrollment protocol's UTF-8 limit, with a minimum in characters.
            return Array.from(password).length >= minimum
                && encodeURIComponent(password).replace(/%[0-9A-F]{2}/g, "x").length <= 511
        } catch (error) {
            return false
        }
    }

    function clearPasswords(): void {
        recovery.clear()
        confirmation.clear()
        recovery.showPassword = false
        confirmation.showPassword = false
    }

    function resetChoice(): void {
        enrollment.cancel()
        clearPasswords()
        requestFailed = false
        later.checked = false
        reuse.checked = false
    }

    function scheduleEncryption(): void {
        const account = AccountController.password
        requestFailed = !enrollment.request(useAccountPassword ? account : recovery.text, account)
        if (requestFailed)
            enrollment.refresh()
        else
            clearPasswords()
    }

    contentItem: Controls.ScrollView {
        id: scroll

        clip: true
        contentWidth: availableWidth

        function keepVisible(field: Item): void {
            if (!field.activeFocus || !field.visible)
                return
            const flickable = contentItem
            const top = field.mapToItem(form, 0, 0).y
            const bottom = top + field.height
            if (top < flickable.contentY)
                flickable.contentY = top
            else if (bottom > flickable.contentY + availableHeight)
                flickable.contentY = bottom - availableHeight
        }

        onAvailableHeightChanged: {
            keepVisible(recovery)
            keepVisible(confirmation)
        }

        ColumnLayout {
            id: form
            width: scroll.availableWidth
            spacing: Kirigami.Units.smallSpacing

            Controls.Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: i18nd("org.uke.plasmasetup.encryption",
                    "Keep the tablet plugged in until encryption finishes.")
            }
            GridLayout {
                visible: !later.checked && !enrollment.pending
                Layout.fillWidth: true
                columns: width >= Kirigami.Units.gridUnit * 30 ? 2 : 1
                columnSpacing: Kirigami.Units.largeSpacing
                rowSpacing: 0
                Repeater {
                    model: [
                        { label: i18nd("org.uke.plasmasetup.encryption", "Battery"),
                          state: typeof enrollment.requirements.battery === "number"
                                    && typeof enrollment.requirements.minimum === "number"
                              ? i18nd("org.uke.plasmasetup.encryption", "%1% · minimum %2%",
                                    enrollment.requirements.battery, enrollment.requirements.minimum)
                              : page.requirementState(null) },
                        { label: i18nd("org.uke.plasmasetup.encryption", "External power"),
                          state: page.requirementState(enrollment.requirements.power) },
                        { label: i18nd("org.uke.plasmasetup.encryption", "Boot slot %1", "A"),
                          state: page.requirementState(enrollment.requirements.slotA) },
                        { label: i18nd("org.uke.plasmasetup.encryption", "Boot slot %1", "B"),
                          state: page.requirementState(enrollment.requirements.slotB) },
                        { label: i18nd("org.uke.plasmasetup.encryption", "Boot approval"),
                          state: page.requirementState(enrollment.requirements.approval) },
                        { label: i18nd("org.uke.plasmasetup.encryption", "Linux storage"),
                          state: page.requirementState(enrollment.requirements.storage) }
                    ]
                    delegate: Controls.Label {
                        required property var modelData
                        Layout.fillWidth: true
                        wrapMode: Text.Wrap
                        text: i18nd("org.uke.plasmasetup.encryption", "%1: %2", modelData.label, modelData.state)
                    }
                }
            }
            Controls.Button {
                objectName: "refreshRequirements"
                visible: !later.checked && !enrollment.pending
                enabled: !enrollment.checking
                text: enrollment.checking
                    ? i18nd("org.uke.plasmasetup.encryption", "Checking requirements…")
                    : i18nd("org.uke.plasmasetup.encryption", "Check requirements again")
                onClicked: enrollment.refresh()
            }
            Controls.Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: i18nd("org.uke.plasmasetup.encryption",
                    "The hardware key unlocks Linux at startup. With an unlocked bootloader, another system can request it.")
            }
            Controls.CheckBox {
                id: reuse
                objectName: "reuseAccountPassword"
                Layout.fillWidth: true
                visible: page.accountReuseAvailable && !page.accountStrongEnough && !enrollment.pending && !later.checked
                text: i18nd("org.uke.plasmasetup.encryption", "Use my short account password for recovery (less secure)")
                onToggled: {
                    page.clearPasswords()
                    page.requestFailed = false
                }
                contentItem: Controls.Label {
                    leftPadding: reuse.indicator.width + reuse.spacing
                    text: reuse.text
                    wrapMode: Text.Wrap
                    verticalAlignment: Text.AlignVCenter
                }
            }
            Controls.Label {
                Layout.fillWidth: true
                visible: !later.checked
                wrapMode: Text.Wrap
                text: page.useAccountPassword
                    ? i18nd("org.uke.plasmasetup.encryption",
                        "Save your current account password for disk recovery, even if you change it later.")
                    : i18nd("org.uke.plasmasetup.encryption",
                        "Save this recovery password. Use at least %1 characters.", page.minimumLength)
            }
            Kirigami.PasswordField {
                id: recovery
                objectName: "recoveryPassword"
                Layout.fillWidth: true
                visible: !page.useAccountPassword && !enrollment.pending && !later.checked
                maximumLength: 511
                placeholderText: i18nd("org.uke.plasmasetup.encryption", "Recovery password")
                Accessible.name: placeholderText
                onActiveFocusChanged: Qt.callLater(scroll.keepVisible, recovery)
                onTextEdited: page.requestFailed = false
                onAccepted: confirmation.forceActiveFocus()
            }
            Kirigami.PasswordField {
                id: confirmation
                objectName: "confirmRecoveryPassword"
                Layout.fillWidth: true
                visible: recovery.visible
                maximumLength: recovery.maximumLength
                placeholderText: i18nd("org.uke.plasmasetup.encryption", "Confirm recovery password")
                Accessible.name: placeholderText
                onActiveFocusChanged: Qt.callLater(scroll.keepVisible, confirmation)
                onTextEdited: page.requestFailed = false
                onAccepted: {
                    if (encrypt.enabled)
                        page.scheduleEncryption()
                }
            }
            Controls.Label {
                Layout.fillWidth: true
                visible: confirmation.visible && confirmation.length > 0
                    && !confirmation.activeFocus && confirmation.text !== recovery.text
                wrapMode: Text.Wrap
                text: i18nd("org.uke.plasmasetup.encryption", "Passwords must match")
            }
            Controls.Button {
                id: encrypt
                objectName: "encryptAfterSetup"
                enabled: enrollment.pending || (!enrollment.checking
                    && enrollment.requirements.ready !== false
                    && (page.useAccountPassword
                        || (page.validRecoveryPassword(recovery.text, page.minimumLength) && recovery.text === confirmation.text)))
                text: enrollment.pending
                    ? i18nd("org.uke.plasmasetup.encryption", "Cancel encryption")
                    : i18nd("org.uke.plasmasetup.encryption", "Encrypt after setup")
                visible: !later.checked
                onClicked: {
                    if (enrollment.pending)
                        page.resetChoice()
                    else
                        page.scheduleEncryption()
                }
            }
            Kirigami.InlineMessage {
                objectName: "enrollmentError"
                Layout.fillWidth: true
                type: Kirigami.MessageType.Error
                visible: page.requestFailed
                text: i18nd("org.uke.plasmasetup.encryption",
                    "Encryption could not be scheduled. Check the requirements and try again.")
            }
            Controls.Label {
                Layout.fillWidth: true
                visible: enrollment.pending
                wrapMode: Text.Wrap
                text: i18nd("org.uke.plasmasetup.encryption",
                    "Finish setup within five minutes. The tablet will restart to encrypt the disk.")
            }
            Controls.CheckBox {
                id: later
                objectName: "encryptionLater"
                Layout.fillWidth: true
                visible: !enrollment.pending
                text: i18nd("org.uke.plasmasetup.encryption", "Set up later")
                onToggled: {
                    page.clearPasswords()
                    page.requestFailed = false
                }
            }
        }
    }
}
