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
    readonly property var profileState: settings.kwinFallback
    readonly property var profiles: [
        { id: "direct-scanout-off", title: i18n("Composited display"), description: i18n("Disables direct scanout.") },
        { id: "software-cursor", title: i18n("Software cursor"), description: i18n("Draws the cursor as part of the composed scene.") },
        { id: "buffer-age-off", title: i18n("Full repaint"), description: i18n("Repaints the full output to investigate stale regions.") },
        { id: "plane-color-off", title: i18n("DRM plane color fallback"), description: i18n("Disables KWin’s DRM plane color pipeline.") },
        { id: "compatibility", title: i18n("Combined compatibility"), description: i18n("Uses compositor rendering, software cursor and full repaint together.") },
        { id: "overlays-off", title: i18n("Hardware overlays off"), description: i18n("Excludes hardware overlay layers from KWin composition.") },
        { id: "video-scanout", title: i18n("Hardware video scanout"), description: i18n("Enables hardware overlays and the DRM plane color pipeline.") }
    ]
    property int selected: 0
    readonly property var profile: profiles[selected]
    readonly property bool stateKnown: profileState.known === true && profileState.profile === profile.id
    heading: i18n("KWin graphics fallbacks")

    Component.onCompleted: {
        const saved = profiles.findIndex(item => item.id === profileState.profile)
        if (saved >= 0) selected = saved
        settings.runKwinFallback(profile.id, "status")
    }

    FormCard.FormComboBoxDelegate {
        objectName: "kwinFallbackSelector"
        text: i18n("Profile")
        model: panel.profiles
        textRole: "title"
        currentIndex: panel.selected
        enabled: !panel.profileState.busy
        displayMode: width < Kirigami.Units.gridUnit * 30
            ? FormCard.FormComboBoxDelegate.Dialog : FormCard.FormComboBoxDelegate.ComboBox
        onActivated: index => {
            panel.selected = index
            panel.settings.runKwinFallback(panel.profile.id, "status")
        }
    }
    SettingsNote {
        text: panel.profile.description
    }
    SafeText {
        text: i18n("Profile configuration")
        description: panel.profileState.busy ? i18n("Checking…")
            : !panel.stateKnown ? i18n("Unknown")
            : panel.profileState.configured ? i18n("Configured") : i18n("Off")
    }
    Kirigami.InlineMessage {
        Layout.fillWidth: true
        visible: text.length > 0
        type: Kirigami.MessageType.Warning
        text: panel.profileState.message || ""
    }
    SettingsNote {
        text: panel.profileState.reloadPending
            ? i18n("The profile was removed. The user service manager reload is pending.")
            : i18n("Changes apply when KWin next starts.")
    }
    FormCard.FormButtonDelegate {
        objectName: "kwinFallbackRefresh"
        text: i18n("Refresh profile status")
        enabled: !panel.profileState.busy
        onClicked: panel.settings.runKwinFallback(panel.profile.id, "status")
    }
    FormCard.FormButtonDelegate {
        objectName: "kwinFallbackToggle"
        text: panel.stateKnown && panel.profileState.configured ? i18n("Restore profile defaults") : i18n("Configure profile")
        enabled: !panel.readOnly && panel.stateKnown && !panel.profileState.busy
        onClicked: {
            review.action = panel.profileState.configured ? "restore" : "enable"
            review.open()
        }
    }

    readonly property FormCard.FormCardDialog review: FormCard.FormCardDialog {
        id: review
        property string action: ""
        objectName: "kwinFallbackReview"
        parent: Controls.Overlay.overlay
        title: panel.profile.title
        width: Math.min(parent.width - Kirigami.Units.largeSpacing * 2, Kirigami.Units.gridUnit * 28)
        height: Math.min(implicitHeight, parent.height - Kirigami.Units.largeSpacing * 2)
        standardButtons: Controls.Dialog.Cancel
        SettingsNote {
            text: review.action === "restore"
                ? i18n("Remove this profile for the next KWin start.")
                : panel.profile.description + " " + i18n("Changes apply when KWin next starts.")
        }
        FormCard.FormButtonDelegate {
            objectName: "kwinFallbackConfirm"
            text: review.action === "restore" ? i18n("Restore") : i18n("Configure")
            enabled: !panel.readOnly && panel.stateKnown && !panel.profileState.busy
            onClicked: {
                panel.settings.runKwinFallback(panel.profile.id, review.action)
                review.close()
            }
        }
    }
}
