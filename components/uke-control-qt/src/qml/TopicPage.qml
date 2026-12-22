// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

FormCard.FormCardPage {
    background: PageSurface {}
    id: page
    objectName: "topicPage"
    required property var appWindow
    required property string topicId
    property bool firstFace: false
    readonly property var settings: backend.settings
    readonly property var information: settings.information
    readonly property bool isCharging: topicId === "charging"
    readonly property bool showConnectionsFirst: topicId === "usb" || topicId === "nfc"
    readonly property real readingColumnWidth: Kirigami.Units.gridUnit * 64
    readonly property bool dedicatedActions: isCharging || ["updates", "kernel", "display", "led"].includes(topicId)
    property string editAction: ""
    readonly property bool editing: editAction.length > 0 && backend.guide.id === editAction
    readonly property var topicActions: (settings.topic.changes || []).filter(action =>
        !["usb.role", "display.lanes", "display.compression-set"].includes(action.id))
    function edit(id, submitWithoutOptions = false) {
        if (backend.openAction(id)) {
            editAction = id
            if (submitWithoutOptions && (backend.guide.parameters || []).length === 0) backend.submit()
        }
    }
    function showSinglePreference() {
        if (page.appWindow.changingPage || page.appWindow.pageStack.currentItem !== page || settings.topic.id !== topicId || backend.readOnly || settings.topic.canApply === false || dedicatedActions) return
        const choices = page.topicActions
        if (choices.length === 1 && !editing) edit(choices[0].id)
    }
    Component.onCompleted: {
        if (topicId === "kernel") settings.bootSelector.refresh()
        Qt.callLater(showSinglePreference)
    }
    Connections { target: page.settings; function onChanged() { page.showSinglePreference() } }
    component PagePanel: Loader {
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        Layout.maximumWidth: page.readingColumnWidth
        Layout.alignment: Qt.AlignHCenter
        Layout.margins: Kirigami.Units.largeSpacing
        visible: active
    }
    title: settings.topic.title || ""
    Kirigami.InlineMessage {
        Layout.fillWidth: true
        Layout.maximumWidth: page.readingColumnWidth
        Layout.alignment: Qt.AlignHCenter
        Layout.margins: Kirigami.Units.largeSpacing
        visible: backend.simulation || backend.readOnly
        type: Kirigami.MessageType.Information
        text: backend.simulation ? i18n("Simulation — sample data only. Changes are disabled.") : i18n("Read-only session")
    }
    Kirigami.InlineMessage {
        Layout.fillWidth: true
        Layout.maximumWidth: page.isCharging ? page.readingColumnWidth : Number.POSITIVE_INFINITY
        Layout.alignment: Qt.AlignHCenter
        Layout.leftMargin: page.isCharging ? Kirigami.Units.largeSpacing : 0
        Layout.rightMargin: Layout.leftMargin
        visible: settings.notice.length > 0
        type: Kirigami.MessageType.Warning
        text: settings.notice
    }
    PagePanel {
        active: page.topicId === "storage"
        sourceComponent: Component { StoragePartitions { settings: page.settings } }
    }
    PagePanel {
        active: page.topicId === "storage"
        sourceComponent: Component {
            StorageCopyPanel { settings: page.settings; readOnly: backend.readOnly || backend.simulation }
        }
    }
    PagePanel {
        active: page.topicId === "storage"
        sourceComponent: Component {
            SettingsSection {
                id: ufsPanel
                readonly property var sample: page.settings.ufsEvents
                heading: i18n("UFS error counters")
                FormCard.FormButtonDelegate {
                    objectName: "ufsEventSample"
                    text: i18n("Sample error counters")
                    description: i18n("Compare storage controller counters one second apart.")
                    enabled: !ufsPanel.sample.busy
                    onClicked: page.settings.sampleUfsEvents()
                }
                Controls.BusyIndicator {
                    Layout.alignment: Qt.AlignHCenter
                    running: !!ufsPanel.sample.busy
                    visible: running
                }
                Kirigami.InlineMessage {
                    Layout.fillWidth: true
                    type: Kirigami.MessageType.Warning
                    text: ufsPanel.sample.message || ""
                    visible: text.length > 0
                }
                SafeText {
                    text: ufsPanel.sample.duration || ""
                    visible: text.length > 0
                }
                Repeater {
                    model: ufsPanel.sample.controllers || []
                    delegate: ColumnLayout {
                        id: controller
                        required property var modelData
                        Layout.fillWidth: true
                        spacing: 0
                        SafeText {
                            Layout.fillWidth: true
                            text: controller.modelData.title || controller.modelData.summary
                            description: controller.modelData.title ? controller.modelData.summary : ""
                        }
                        Repeater {
                            model: controller.modelData.rows
                            delegate: SafeText {
                                required property var modelData
                                Layout.fillWidth: true
                                text: modelData.title
                                description: modelData.value
                            }
                        }
                    }
                }
            }
        }
    }
    PagePanel {
        active: page.topicId === "cpu"
        sourceComponent: Component {
            SettingsSection {
                readonly property var policy: page.settings.hardwarePolicies
                heading: i18n("Sleep CPU hotplug")
                FormCard.FormSwitchDelegate {
                    objectName: "cpuSleepHotplug"
                    text: i18n("Turn off performance cores during sleep")
                    description: i18n("Keep efficiency cores online and bring the other cores back on wake.")
                    checked: policy.cpuEnabled === true
                    enabled: !backend.readOnly && policy.cpuAvailable && !policy.busy
                    onToggled: page.settings.setHardwarePolicy("cpu", checked)
                }
                SettingsNote {
                    visible: !policy.cpuAvailable || policy.error.length > 0
                    text: policy.error || i18n("This kernel and Uke Control version do not expose sleep hotplug.")
                }
            }
        }
    }
    PagePanel {
        active: page.topicId === "support"
        sourceComponent: Component { ReportInspector { settings: page.settings } }
    }
    PagePanel {
        active: page.topicId === "fex-apps"
        sourceComponent: Component {
            FexShortcutPanel { settings: page.settings; readOnly: backend.readOnly || backend.simulation }
        }
    }
    PagePanel {
        active: page.topicId === "immersive-media"
        sourceComponent: Component {
            ImmersiveMediaPanel { settings: page.settings; readOnly: backend.readOnly || backend.simulation }
        }
    }
    PagePanel {
        active: page.topicId === "hdr-conversion"
        sourceComponent: Component {
            HdrConversionPanel { settings: page.settings; readOnly: backend.readOnly || backend.simulation }
        }
    }
    PagePanel {
        active: page.topicId === "local-ai"
        sourceComponent: Component {
            LocalAiPanel { settings: page.settings; readOnly: backend.readOnly || backend.simulation }
        }
    }
    PagePanel {
        active: page.topicId === "profiles"
        sourceComponent: Component {
            ShaderShortcutPanel { settings: page.settings; readOnly: backend.readOnly || backend.simulation }
        }
    }
    PagePanel {
        active: page.topicId === "profiles"
        sourceComponent: Component {
            CpuBoostShortcutPanel { settings: page.settings; readOnly: backend.readOnly || backend.simulation }
        }
    }
    PagePanel {
        active: page.topicId === "profiles"
        sourceComponent: Component {
            ThpShortcutPanel { settings: page.settings; readOnly: backend.readOnly || backend.simulation }
        }
    }
    PagePanel {
        active: page.topicId === "profiles"
        sourceComponent: Component {
            PressureTaskPanel { settings: page.settings; readOnly: backend.readOnly || backend.simulation }
        }
    }
    PagePanel {
        active: page.topicId === "diagnostics"
        sourceComponent: Component { RuntimePowerPanel { settings: page.settings } }
    }
    PagePanel {
        active: ["cpu", "gpu", "sensors", "manager-overview", "memory", "storage", "thermal", "profiles", "diagnostics"].includes(page.topicId)
        sourceComponent: Component { KernelManagerView { mode: page.topicId; appWindow: page.appWindow; currentPage: page.appWindow.pageStack.currentItem === page && settings.topic.id === page.topicId } }
    }
    PagePanel {
        active: Object.keys(settings.bootReport).length > 0
        sourceComponent: Component { UpdateStatusView { report: settings.bootReport } }
    }
    PagePanel {
        active: page.topicId === "kernel" && Object.keys(settings.bootReport).length > 0
        sourceComponent: Component { BootSelection { settings: page.settings } }
    }
    PagePanel {
        active: page.topicId === "kernel" && Object.keys(page.settings.bootSelector.preferences).length > 0
        sourceComponent: Component {
            BootSelectorPanel { controller: page.settings.bootSelector; readOnly: backend.readOnly }
        }
    }
    PagePanel {
        active: page.topicId === "updates"
        sourceComponent: Component { SystemUpdatePanel { settings: page.settings; appWindow: page.appWindow } }
    }
    PagePanel {
        active: page.topicId === "changelog"
        sourceComponent: Component { ChangelogView { settings: page.settings } }
    }
    PagePanel {
        active: page.topicId === "system-errors"
        sourceComponent: Component { SystemErrorsView { settings: page.settings } }
    }
    PagePanel {
        active: page.topicId === "usb"
        sourceComponent: Component {
            TileGrid {
                minimumTileWidth: Kirigami.Units.gridUnit * 25
                UsbRoleView { topicPage: page }
                SettingsSection {
                    id: developerPanel
                    readonly property var developer: page.settings.usbDeveloper
                    heading: i18n("USB developer mode")
                    SafeText {
                        text: i18n("USB serial connection")
                        description: i18n("Use a USB cable to connect a computer to the tablet’s serial port. Sign in with your Linux account if a serial login prompt is configured.")
                    }
                    SettingsNote {
                        visible: !developerPanel.developer.available || !developerPanel.developer.readyToStart
                        text: !developerPanel.developer.available ? i18n("This boot profile does not currently report USB developer support.")
                                                   : i18n("Connect the tablet in USB Device mode to start a serial session.")
                    }
                    FormCard.FormButtonDelegate {
                        objectName: "usbDeveloperStart"
                        text: i18n("Start serial session")
                        enabled: developerPanel.developer.available && developerPanel.developer.readyToStart && !developerPanel.developer.busy && !backend.readOnly && !page.settings.usbProtection.chargeOnly
                        onClicked: page.settings.setUsbDeveloper(true)
                    }
                    FormCard.FormButtonDelegate {
                        objectName: "usbDeveloperStop"
                        text: i18n("Stop serial session")
                        enabled: developerPanel.developer.available && !developerPanel.developer.busy && !backend.readOnly
                        onClicked: page.settings.setUsbDeveloper(false)
                    }
                    Controls.BusyIndicator {
                        Layout.alignment: Qt.AlignHCenter
                        running: developerPanel.developer.busy
                        visible: running
                    }
                    Kirigami.InlineMessage {
                        Layout.fillWidth: true
                        visible: developerPanel.developer.message.length > 0
                        text: developerPanel.developer.message
                        type: developerPanel.developer.failed ? Kirigami.MessageType.Warning : Kirigami.MessageType.Positive
                    }
                }
                DisplayLinkPanel { settings: page.settings; appWindow: page.appWindow }
                DisplayPlanPanel { settings: page.settings }
            }
        }
    }
    PagePanel {
        active: page.topicId === "nfc"
        sourceComponent: Component { NfcView {} }
    }
    PagePanel {
        active: page.topicId === "sound"
        sourceComponent: Component {
            AudioOutputsPanel {
                outputs: page.settings.audioOutputs
                priorities: page.settings.audioPriorities
                readOnly: backend.readOnly || backend.simulation
            }
        }
    }
    PagePanel {
        active: page.topicId === "face-unlock"
        sourceComponent: Component {
            FaceUnlockPanel {
                enrollOnReady: page.firstFace
                settings: page.settings
                readOnly: backend.readOnly || backend.simulation
            }
        }
    }
    PagePanel {
        active: page.topicId === "remote-desktop"
        sourceComponent: Component {
            RemoteDesktopPanel {
                settings: page.settings
                readOnly: backend.readOnly || backend.simulation
            }
        }
    }
    PagePanel {
        active: page.topicId === "infrared"
        sourceComponent: Component { InfraredPanel { settings: page.settings } }
    }
    PagePanel {
        active: page.topicId === "led"
        sourceComponent: Component { NotificationLedPanel { settings: page.settings; readOnly: backend.readOnly || backend.simulation } }
    }
    PagePanel {
        active: page.topicId === "display"
        sourceComponent: Component { DisplayPreferencesPanel { settings: page.settings; appWindow: page.appWindow } }
    }
    PagePanel {
        active: page.topicId === "display"
        sourceComponent: Component {
            KwinFallbackPanel {
                settings: page.settings
                readOnly: backend.readOnly || backend.simulation
            }
        }
    }
    PagePanel {
        active: page.topicId === "about"
        sourceComponent: Component {
            ColumnLayout {
                spacing: Kirigami.Units.largeSpacing

                Controls.BusyIndicator {
                    Layout.alignment: Qt.AlignHCenter
                    running: page.settings.deviceInventoryLoading || page.settings.busy
                    visible: running
                }
                Kirigami.PlaceholderMessage {
                    objectName: "emptyDeviceInformation"
                    Layout.fillWidth: true
                    visible: !page.settings.deviceInventoryLoading && !page.settings.busy
                             && page.settings.deviceInformation.length === 0
                    text: i18n("No hardware names could be read.")
                }
                Repeater {
                    model: page.settings.deviceInformation
                    delegate: ColumnLayout {
                        id: inventoryGroup
                        required property var modelData
                        Layout.fillWidth: true
                        spacing: Kirigami.Units.mediumSpacing

                        Kirigami.Heading {
                            Layout.fillWidth: true
                            level: 3
                            text: inventoryGroup.modelData.title
                            wrapMode: Text.Wrap
                        }
                        InformationGrid {
                            Layout.maximumWidth: Number.POSITIVE_INFINITY
                            Layout.margins: 0
                            minimumTileWidth: Kirigami.Units.gridUnit * 14
                            sections: inventoryGroup.modelData.cards
                        }
                    }
                }
            }
        }
    }
    PagePanel {
        active: page.topicId === "about-uke"
        sourceComponent: Component { AboutUke {} }
    }
    PagePanel {
        active: page.topicId === "flashlight"
        sourceComponent: Component { FlashlightPanel { settings: page.settings } }
    }
    PagePanel {
        active: page.isCharging
        sourceComponent: Component { ChargingPanel {
                appWindow: page.appWindow
                settings: page.settings
                information: page.information
                currentPage: page.appWindow.pageStack.currentItem === page && settings.topic.id === page.topicId
            } }
    }
    Component {
        id: informationPanel
        ColumnLayout {
            Layout.fillWidth: true
            Kirigami.Heading {
                visible: page.topicActions.length > 0 && !page.dedicatedActions
                Layout.fillWidth: true
                Layout.maximumWidth: readings.width
                Layout.alignment: Qt.AlignHCenter
                level: 3
                text: i18n("Reported information")
            }
            InformationGrid {
                id: readings
                objectName: "informationTiles"
                Layout.maximumWidth: page.readingColumnWidth
                sections: page.information
            }
        }
    }
    Loader {
        Layout.fillWidth: true
        active: !page.isCharging && !page.showConnectionsFirst &&
                !["flashlight", "updates", "about", "display", "led"].includes(page.topicId) &&
                page.information.length > 0
        sourceComponent: informationPanel
    }
    FormCard.FormHeader {
        visible: actionList.visible
        title: i18n("Settings and actions")
    }
    Kirigami.InlineMessage {
        Layout.fillWidth: true
        visible: !page.isCharging && !settings.busy && settings.topic.canApply === false
        type: Kirigami.MessageType.Information
        text: settings.topic.blockedReason || ""
    }
    FormCard.FormCard {
        id: actionList
        visible: !page.dedicatedActions && (page.topicActions.length > 1 || (page.topicActions.length === 1 && !page.editing))
        Repeater {
            model: page.topicActions
            delegate: FormCard.FormButtonDelegate {
                required property var modelData
                objectName: "topicAction_" + modelData.id
                text: modelData.title
                highlighted: page.editing && page.editAction === modelData.id
                enabled: settings.topic.canApply !== false && (!backend.readOnly || modelData.read)
                Accessible.name: text
                onClicked: { settings.stop(); page.edit(modelData.id, true) }
            }
        }
    }
    Loader {
        Layout.fillWidth: true
        active: page.editing && page.appWindow.pageStack.currentItem === page
        sourceComponent: Component { PreferenceEditor {} }
    }
    Loader {
        Layout.fillWidth: true
        active: page.showConnectionsFirst && page.information.length > 0
        sourceComponent: informationPanel
    }
    FormCard.FormCard {
        visible: !["about-uke", "changelog", "system-errors"].includes(page.topicId)
        maximumWidth: page.readingColumnWidth
        Repeater {
            model: page.isCharging ? page.topicActions : []
            delegate: FormCard.FormButtonDelegate {
                required property var modelData
                text: modelData.id === "charge.mode" ? i18n("Other charging policies")
                    : modelData.id === "charge.limit" ? i18n("Charge limit command") : modelData.title
                enabled: !backend.readOnly && (modelData.id.startsWith("wake.") || settings.topic.canApply !== false)
                onClicked: page.appWindow.openGuide(modelData.id)
            }
        }
        FormCard.FormButtonDelegate {
            text: i18n("Technical tools")
            description: i18n("Additional observations and expert actions")
            icon.name: themeIcons.names["utilities-terminal"]
            Accessible.name: text
            onClicked: page.appWindow.openCatalog(settings.topic.area)
        }
    }
}
