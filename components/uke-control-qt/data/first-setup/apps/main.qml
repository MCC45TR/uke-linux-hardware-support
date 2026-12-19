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

    property int selectedMask: 0
    available: !AccountController.hasExistingUsers && installer.available
    nextEnabled: !installer.busy && selectedMask === 0

    QuickApplications {
        id: installer
        onChanged: {
            if (stage === 3)
                page.selectedMask &= ~installed
        }
    }

    contentItem: Controls.ScrollView {
        id: scroll
        clip: true
        contentWidth: availableWidth

        ColumnLayout {
            width: scroll.availableWidth
            spacing: Kirigami.Units.smallSpacing

            Repeater {
                model: ["Google Chrome", "SolidCraft", "Brave", "Firefox", "Blender"]
                delegate: Controls.CheckBox {
                    required property int index
                    required property string modelData
                    readonly property int bit: 1 << index
                    readonly property bool installed: (installer.installed & bit) !== 0
                    objectName: "appChoice" + index
                    Layout.fillWidth: true
                    text: modelData
                    checked: installed || (page.selectedMask & bit) !== 0
                    enabled: !installed && !installer.busy
                    onToggled: {
                        if (checked)
                            page.selectedMask |= bit
                        else
                            page.selectedMask &= ~bit
                    }
                }
            }

            Controls.Button {
                objectName: "installSelectedApps"
                enabled: !installer.busy && page.selectedMask !== 0
                icon.name: "download"
                text: i18nd("org.uke.plasmasetup.apps", "Install selected apps")
                onClicked: installer.install(page.selectedMask)
            }

            Controls.ProgressBar {
                Layout.fillWidth: true
                visible: installer.busy
                indeterminate: true
            }

            Controls.Label {
                Layout.fillWidth: true
                visible: installer.busy || installer.stage === 3
                wrapMode: Text.Wrap
                text: installer.stage === 1
                    ? i18nd("PackageKit", "Downloading repository information")
                    : installer.stage === 2
                    ? i18nd("PackageKit", "Installing packages")
                    : i18nd("PackageKit", "Installed")
            }

            Kirigami.InlineMessage {
                Layout.fillWidth: true
                visible: installer.stage === 4 || installer.stage === 5
                type: Kirigami.MessageType.Error
                text: installer.stage === 5
                    ? i18nd("org.uke.plasmasetup.apps", "Disk encryption is pending. Cancel that request before installing apps.")
                    : i18nd("PackageKit", "Failed to install packages")
            }

            Controls.Label {
                Layout.fillWidth: true
                Layout.topMargin: Kirigami.Units.largeSpacing
                wrapMode: Text.Wrap
                text: i18nd("org.uke.plasmasetup.apps", "You can install more apps later from the software store (Discover).")
            }
        }
    }
}
