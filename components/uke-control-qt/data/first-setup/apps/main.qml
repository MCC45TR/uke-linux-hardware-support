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

    contentItem: ColumnLayout {
        spacing: Kirigami.Units.smallSpacing

        Controls.ScrollView {
            id: scroll
            objectName: "quickAppsList"
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 0
            clip: true
            contentWidth: availableWidth

            GridLayout {
                width: scroll.availableWidth
                columns: width >= Kirigami.Units.gridUnit * 23 ? 2 : 1
                columnSpacing: Kirigami.Units.largeSpacing
                rowSpacing: Kirigami.Units.smallSpacing

                Repeater {
                    model: installer.applicationNames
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
            objectName: "installProgress"
            Layout.fillWidth: true
            visible: installer.busy || installer.stage === 3
            from: 0
            to: 2
            value: installer.stage === 3 ? 2 : installer.stage === 2 ? 1 : 0
        }

        Controls.Label {
            Layout.fillWidth: true
            visible: installer.busy || installer.stage === 3
            wrapMode: Text.Wrap
            text: {
                switch (installer.stage) {
                case 1: return i18nd("PackageKit", "Downloading repository information")
                case 6: return i18nd("PackageKit", "Downloading packages")
                case 2: return i18nd("PackageKit", "Installing packages")
                default: return i18nd("PackageKit", "Installed")
                }
            }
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
            wrapMode: Text.Wrap
            text: i18nd("org.uke.plasmasetup.apps", "You can install more apps later from the software store (Discover).")
        }
    }
}
