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

    property bool requested: false
    property bool failed: false
    available: !AccountController.hasExistingUsers && request.available
    nextEnabled: !failed

    FaceSetupRequest { id: request }

    function choose(enroll: bool): void {
        failed = !request.save(enroll ? AccountController.username : "")
        if (!failed) {
            requested = enroll
            nextRequested()
        }
    }

    function resetChoice(): void {
        requested = false
        failed = !request.save("")
    }

    // A restarted wizard or an edited account needs a fresh decision.
    Component.onCompleted: if (available) resetChoice()
    Connections {
        target: AccountController
        function onUsernameChanged() { if (page.requested || page.failed) page.resetChoice() }
        function onPasswordChanged() { if (page.requested || page.failed) page.resetChoice() }
    }

    function onPageActivated(): void {
        if (requested)
            setup.forceActiveFocus(Qt.TabFocusReason)
        else
            skip.forceActiveFocus(Qt.TabFocusReason)
    }

    contentItem: Controls.ScrollView {
        id: scroll
        clip: true
        contentWidth: availableWidth
        ColumnLayout {
            width: scroll.availableWidth
            spacing: Kirigami.Units.largeSpacing
            Kirigami.Icon {
                Layout.alignment: Qt.AlignHCenter
                Layout.preferredWidth: Kirigami.Units.iconSizes.huge
                Layout.preferredHeight: Kirigami.Units.iconSizes.huge
                source: "edit-image-face-detect-symbolic"
                Accessible.ignored: true
            }
            Kirigami.Heading {
                Layout.fillWidth: true
                level: 2
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                text: i18nd("org.uke.plasmasetup.face", "Would you like to set up face unlock?")
            }
            Controls.Label {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                text: i18nd("org.uke.plasmasetup.face", "Enrollment starts at your first sign-in. Your password still works.")
            }
            Kirigami.InlineMessage {
                Layout.fillWidth: true
                visible: page.failed
                type: Kirigami.MessageType.Error
                text: i18nd("org.uke.plasmasetup.face", "Could not save your choice.")
            }
            Controls.Button {
                id: setup
                objectName: "setupFace"
                Layout.alignment: Qt.AlignHCenter
                Layout.maximumWidth: scroll.availableWidth
                enabled: AccountController.username.length > 0
                icon.name: page.requested ? "dialog-ok-apply" : "camera-web"
                text: i18nd("org.uke.plasmasetup.face", "Set up")
                onClicked: page.choose(true)
            }
            Controls.Button {
                id: skip
                objectName: "skipFace"
                Layout.alignment: Qt.AlignHCenter
                Layout.maximumWidth: scroll.availableWidth
                text: i18nd("org.uke.plasmasetup.face", "Skip")
                onClicked: page.choose(false)
            }
        }
    }
}
