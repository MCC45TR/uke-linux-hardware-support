// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

SettingsSection {
    id: panel
    required property var settings
    required property bool readOnly
    readonly property var share: settings.remoteDesktop
    readonly property var durations: [1, 5, 15, 30, 60, 120]
    property int durationIndex: 3
    property int pendingMinutes: 0
    heading: i18n("Plasma remote desktop")

    Component.onCompleted: settings.runRemoteDesktop("status", 0)
    onShareChanged: {
        if (pendingMinutes <= 0 || share.busy)
            return
        if (share.port) {
            expiry.interval = pendingMinutes * 60000
            expiry.restart()
        }
        pendingMinutes = 0
    }
    Timer {
        id: expiry
        onTriggered: panel.settings.runRemoteDesktop("status", 0)
    }

    SettingsNote {
        text: i18n("Set up a login and certificate in KDE Remote Desktop. Connect to the share through an SSH tunnel.")
    }
    SafeText {
        text: i18n("Desktop sharing")
        description: panel.share.busy ? i18n("Checking…")
            : !panel.share.known ? i18n("Unknown")
            : panel.share.port ? i18n("Listening on %1", "127.0.0.1:" + panel.share.port)
            : panel.share.sharing ? i18n("Starting or stopping") : i18n("Off")
    }
    Kirigami.InlineMessage {
        Layout.fillWidth: true
        visible: text.length > 0
        type: Kirigami.MessageType.Warning
        text: panel.share.message || ""
    }
    FormCard.FormComboBoxDelegate {
        objectName: "remoteDesktopDuration"
        text: i18n("Sharing duration")
        model: panel.durations.map(value => i18n("%1 min", value))
        currentIndex: panel.durationIndex
        enabled: !panel.readOnly && !panel.share.busy && !panel.share.sharing
        displayMode: width < Kirigami.Units.gridUnit * 30
            ? FormCard.FormComboBoxDelegate.Dialog : FormCard.FormComboBoxDelegate.ComboBox
        onActivated: index => panel.durationIndex = index
    }
    FormCard.FormButtonDelegate {
        objectName: "remoteDesktopRefresh"
        text: i18n("Refresh sharing status")
        enabled: !panel.share.busy
        onClicked: panel.settings.runRemoteDesktop("status", 0)
    }
    FormCard.FormButtonDelegate {
        objectName: "remoteDesktopStart"
        text: i18n("Start sharing")
        visible: !panel.share.sharing
        enabled: !panel.readOnly && panel.share.known && !panel.share.busy
        onClicked: {
            review.minutes = panel.durations[panel.durationIndex]
            review.open()
        }
    }
    FormCard.FormButtonDelegate {
        objectName: "remoteDesktopStop"
        text: i18n("Stop sharing")
        visible: !!panel.share.sharing || !panel.share.known && !panel.share.busy
        enabled: !panel.readOnly && !panel.share.busy
        onClicked: {
            expiry.stop()
            panel.settings.runRemoteDesktop("stop", 0)
        }
    }
    readonly property FormCard.FormCardDialog review: FormCard.FormCardDialog {
        id: review
        property int minutes: 30
        objectName: "remoteDesktopReview"
        parent: Controls.Overlay.overlay
        title: i18n("Share this Plasma session")
        width: Math.min(parent.width - Kirigami.Units.largeSpacing * 2, Kirigami.Units.gridUnit * 28)
        height: Math.min(implicitHeight, parent.height - Kirigami.Units.largeSpacing * 2)
        standardButtons: Controls.Dialog.Cancel
        SettingsNote {
            text: i18n("The desktop will be available at 127.0.0.1:13389 for up to %1 min.", review.minutes)
        }
        FormCard.FormButtonDelegate {
            objectName: "remoteDesktopConfirm"
            text: i18n("Start")
            enabled: !panel.readOnly && panel.share.known && !panel.share.busy && !panel.share.sharing
            onClicked: {
                panel.pendingMinutes = review.minutes
                panel.settings.runRemoteDesktop("start", review.minutes)
                review.close()
            }
        }
    }
}
