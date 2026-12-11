// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

SettingsSection {
    id: panel
    required property var settings
    required property bool readOnly
    readonly property var job: settings.shaderShortcut
    readonly property var flatpakList: settings.shaderFlatpaks ?? ({})
    readonly property var flatpakApps: flatpakList.applications ?? []
    readonly property var flatpakChoices: [{title: i18n("Choose an application"), ref: ""}].concat(flatpakApps)
    readonly property bool flatpakMode: source.currentIndex === 1
    readonly property var selectedApp: flatpakApps.find(app => app.ref === flatpakRef)
    readonly property var coldLaunch: settings.flatpakColdLaunch ?? ({})
    readonly property var retention: settings.shaderRetention ?? ({})
    readonly property string retentionProfile: flatpakMode ? selectedApp?.app ?? "" : profile.text
    readonly property string retentionBranch: flatpakMode ? selectedApp?.branch ?? "" : ""
    readonly property bool retentionReady: !readOnly && !retention.busy && retentionProfile.length > 0
                                           && (!flatpakMode || !flatpakList.busy)
    readonly property bool currentRetention: retention.profile === retentionProfile
                                             && retention.branch === retentionBranch && retention.keep === retain.value
    readonly property bool editable: !readOnly && !job.busy
    property bool showResult: false
    property string flatpakRef: ""
    heading: i18n("Mesa shader cache")

    FormCard.FormComboBoxDelegate {
        id: source
        objectName: "shaderSource"
        text: i18n("Application type")
        model: [i18n("Executable"), i18n("Flatpak")]
        enabled: panel.editable
        onActivated: index => {
            panel.showResult = false
            if (index === 1)
                panel.settings.refreshShaderFlatpaks()
        }
    }
    FileDialog {
        id: picker
        title: i18n("Choose an application executable")
        onAccepted: program.text = panel.settings.localPath(selectedFile)
    }
    FormCard.FormTextFieldDelegate {
        id: program
        objectName: "shaderExecutable"
        label: i18n("Executable")
        visible: !panel.flatpakMode
        enabled: panel.editable
        onTextChanged: panel.showResult = false
        trailing: Controls.ToolButton {
            icon.name: "document-open"
            Accessible.name: i18n("Browse for executable")
            onClicked: picker.open()
        }
    }
    FormCard.FormTextFieldDelegate {
        id: profile
        objectName: "shaderProfile"
        label: i18n("Profile name")
        placeholderText: i18n("Letters, numbers, dots, underscores or hyphens")
        validator: RegularExpressionValidator { regularExpression: /^[A-Za-z0-9][A-Za-z0-9._-]{0,126}$/ }
        visible: !panel.flatpakMode
        enabled: panel.editable
        onTextChanged: panel.showResult = false
    }
    FormCard.FormComboBoxDelegate {
        objectName: "shaderFlatpakApp"
        text: i18n("Flatpak application and branch")
        model: panel.flatpakChoices
        textRole: "title"
        currentIndex: Math.max(0, panel.flatpakChoices.findIndex(app => app.ref === panel.flatpakRef))
        visible: panel.flatpakMode
        enabled: panel.editable && !panel.flatpakList.busy && panel.flatpakApps.length > 0
        onActivated: index => {
            panel.flatpakRef = panel.flatpakChoices[index]?.ref ?? ""
            panel.showResult = false
        }
    }
    FormCard.FormButtonDelegate {
        objectName: "refreshShaderFlatpaks"
        text: i18n("Refresh installed Flatpaks")
        icon.name: "view-refresh"
        visible: panel.flatpakMode
        enabled: panel.editable && !panel.flatpakList.busy
        onClicked: {
            panel.showResult = false
            panel.settings.refreshShaderFlatpaks()
        }
    }
    SettingsNote {
        visible: panel.flatpakMode && text.length > 0
        text: panel.flatpakList.busy ? i18n("Looking for installed Flatpak applications…") : panel.flatpakList.message ?? ""
    }
    FormCard.FormSpinBoxDelegate {
        id: size
        objectName: "shaderBudget"
        label: i18n("Cache size (MiB)")
        from: 1
        to: 1024
        value: 128
        enabled: panel.editable
        onValueChanged: panel.showResult = false
    }
    FormCard.FormSwitchDelegate {
        id: versioned
        objectName: "shaderAutomatic"
        text: panel.flatpakMode ? i18n("Separate cache after graphics runtime updates")
                                 : i18n("Separate cache for each Mesa version")
        checked: true
        enabled: panel.editable
        onCheckedChanged: panel.showResult = false
    }
    FormCard.FormButtonDelegate {
        objectName: "createShaderShortcut"
        text: i18n("Create shortcut")
        icon.name: "list-add"
        enabled: panel.editable && (panel.flatpakMode
            ? !panel.flatpakList.busy && !!panel.selectedApp
            : program.text.startsWith("/") && profile.text.length > 0)
        onClicked: {
            panel.showResult = true
            if (panel.flatpakMode) {
                const app = panel.selectedApp
                panel.settings.createFlatpakShaderShortcut(app.app, app.branch, size.value, versioned.checked)
            } else {
                panel.settings.createShaderShortcut(program.text, profile.text, size.value, versioned.checked)
            }
        }
    }
    Kirigami.InlineMessage {
        Layout.fillWidth: true
        type: panel.job.saved ? Kirigami.MessageType.Positive : Kirigami.MessageType.Warning
        text: panel.showResult ? panel.job.message || "" : ""
        visible: text.length > 0
    }

    FormCard.FormButtonDelegate {
        objectName: "launchFlatpakWithFreshCache"
        text: i18n("Launch with a fresh cache")
        description: i18n("Use a temporary Mesa cache for this run. Existing caches are kept.")
        icon.name: "media-playback-start"
        visible: panel.flatpakMode
        enabled: panel.editable && !panel.flatpakList.busy && !!panel.selectedApp && !panel.coldLaunch.busy
        onClicked: {
            const app = panel.selectedApp
            panel.settings.launchFlatpakWithFreshCache(app.app, app.branch, size.value)
        }
    }
    SettingsNote {
        objectName: "flatpakColdLaunchResult"
        visible: panel.flatpakMode && text.length > 0
        text: panel.coldLaunch.ref === panel.selectedApp?.ref
            ? panel.coldLaunch.busy ? i18n("Checking the selected Flatpak…") : panel.coldLaunch.message ?? ""
            : ""
    }

    FormCard.FormSpinBoxDelegate {
        id: retain
        objectName: "shaderRetentionCount"
        label: i18n("Previous Mesa cache generations to keep")
        from: 0
        to: 99
        value: 2
        enabled: !panel.readOnly && !panel.retention.busy
    }
    FormCard.FormButtonDelegate {
        objectName: "shaderRetentionPreview"
        text: i18n("Preview old cache cleanup")
        enabled: panel.retentionReady
        onClicked: panel.settings.requestShaderRetention(panel.retentionProfile, panel.retentionBranch, retain.value, false)
    }
    SettingsNote {
        objectName: "shaderRetentionResult"
        visible: text.length > 0
        text: panel.currentRetention ? (panel.retention.message || "") : ""
    }
    FormCard.FormButtonDelegate {
        objectName: "shaderRetentionReview"
        text: i18n("Clear old cache generations")
        visible: panel.currentRetention && panel.retention.canApply === true
        enabled: panel.retentionReady
        onClicked: {
            confirm.profile = panel.retentionProfile
            confirm.branch = panel.retentionBranch
            confirm.keep = retain.value
            confirm.open()
        }
    }

    readonly property FormCard.FormCardDialog confirmation: FormCard.FormCardDialog {
        id: confirm
        objectName: "shaderRetentionDialog"
        property string profile: ""
        property string branch: ""
        property int keep: 0
        parent: Controls.Overlay.overlay
        title: i18n("Clear old cache generations")
        standardButtons: Controls.Dialog.Cancel
        width: Math.min(parent.width - Kirigami.Units.largeSpacing * 2, Kirigami.Units.gridUnit * 28)
        height: Math.min(implicitHeight, parent.height - Kirigami.Units.largeSpacing * 2)
        SettingsNote {
            text: confirm.branch.length > 0
                ? i18n("Apply the preview to %1 (%2). The current Mesa cache and caches in use are kept.", confirm.profile, confirm.branch)
                : i18n("Apply the preview to %1. The current Mesa cache and caches in use are kept.", confirm.profile)
        }
        FormCard.FormButtonDelegate {
            objectName: "shaderRetentionConfirm"
            text: i18n("Clear old caches")
            enabled: panel.retentionReady && panel.currentRetention && panel.retention.canApply === true
                && confirm.profile === panel.retentionProfile && confirm.branch === panel.retentionBranch
                && confirm.keep === retain.value
            onClicked: {
                panel.settings.requestShaderRetention(confirm.profile, confirm.branch, confirm.keep, true)
                confirm.close()
            }
        }
    }
}
