// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

TileGrid {
    id: panel
    required property var settings
    required property var appWindow
    property string sectionId: ""
    function shows(id) { return !sectionId || sectionId === id }
    readonly property var reading: settings.desktopDisplay
    readonly property var policy: settings.hardwarePolicies ?? ({})
    readonly property var profiles: reading.ambientProfiles ?? []
    readonly property bool canChange: !backend.readOnly && !backend.simulation && !reading.busy
    readonly property string whiteBalanceKey: reading.whiteBalanceAvailable
        ? [reading.whiteBalanceRed, reading.whiteBalanceBlue, reading.whiteBalanceAutomatic ? 1 : 0,
           reading.whiteBalanceStrength].join(",") : ""
    property int redReduction: 0
    property int blueReduction: 0
    property bool automaticWhiteBalance: true
    property int whiteBalanceStrength: 100
    readonly property string whiteBalanceDraft: [redReduction, blueReduction, automaticWhiteBalance ? 1 : 0,
                                                   whiteBalanceStrength].join(",")
    onWhiteBalanceKeyChanged: syncWhiteBalance()
    Component.onCompleted: syncWhiteBalance()

    function syncWhiteBalance() {
        if (!reading.whiteBalanceAvailable)
            return
        redReduction = reading.whiteBalanceRed
        blueReduction = reading.whiteBalanceBlue
        automaticWhiteBalance = reading.whiteBalanceAutomatic
        whiteBalanceStrength = reading.whiteBalanceStrength
    }

    component WhiteBalanceSlider: ColumnLayout {
        id: field
        required property string title
        required property int amount
        signal adjusted(int value)
        RowLayout {
            Layout.fillWidth: true
            Controls.Label { Layout.fillWidth: true; text: field.title; wrapMode: Text.Wrap }
            Controls.Label { text: i18nc("percentage", "%1%", Math.round(slider.value)) }
        }
        Controls.Slider {
            id: slider
            Layout.fillWidth: true
            from: 0
            to: 100
            stepSize: 1
            value: field.amount
            Accessible.name: field.title
            onMoved: field.adjusted(Math.round(value))
        }
    }

    readonly property var miracast: settings.miracast
    readonly property var videoRefresh: settings.videoRefresh ?? ({})
    readonly property bool videoRefreshReady: !backend.readOnly && !backend.simulation
        && videoRefresh.available === true && !videoRefresh.busy
    property list<url> videoQueue: []
    FileDialog {
        id: wirelessVideo
        property string peer
        title: i18n("Choose media to share")
        onAccepted: panel.settings.sendMiracastFile(peer, selectedFile)
    }

    FileDialog {
        id: refreshVideoPicker
        objectName: "refreshVideoPicker"
        property bool addToQueue: false
        title: addToQueue ? i18n("Add a video to the queue") : i18n("Choose a video")
        onAccepted: {
            if (addToQueue)
                panel.videoQueue = [...panel.videoQueue, selectedFile]
            else
                panel.settings.playVideosWithMatchedRefresh([selectedFile])
        }
    }
    function outputDescription(name) {
        if (name.startsWith("DSI-") || name.startsWith("eDP-"))
            return i18n("Built-in display · %1", name)
        if (name.startsWith("DP-") || name.startsWith("HDMI-"))
            return i18n("External display · %1", name)
        if (name.startsWith("Writeback-"))
            return i18n("Screen capture · %1", name)
        return name
    }
    minimumTileWidth: Kirigami.Units.gridUnit * 25
    maximumColumns: shows("performance") ? 2 : 1

    SettingsSection {
        visible: panel.shows("brightness")
        heading: i18n("Screen brightness")
        ColumnLayout {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            RowLayout {
                Layout.fillWidth: true
                Controls.Label { Layout.fillWidth: true; text: i18n("Built-in display brightness"); wrapMode: Text.Wrap }
                Controls.Label {
                    text: panel.reading.manualBrightness >= 0 ? i18nc("percentage", "%1%", Math.round(brightness.value)) : i18n("Not reported")
                }
            }
            Controls.Slider {
                id: brightness
                objectName: "screenBrightness"
                Layout.fillWidth: true
                Layout.minimumHeight: Kirigami.Units.gridUnit * 2
                enabled: panel.canChange && panel.reading.manualBrightness >= 0
                from: 1
                to: 100
                stepSize: 1
                value: Math.max(1, panel.reading.manualBrightness)
                Accessible.name: i18n("Built-in display brightness")
                onMoved: if (!pressed && enabled) panel.settings.setScreenBrightness(Math.round(value))
                onPressedChanged: if (!pressed && enabled && value !== panel.reading.manualBrightness)
                    panel.settings.setScreenBrightness(Math.round(value))
            }
        }
        FormCard.FormSwitchDelegate {
            text: i18n("Automatic brightness")
            description: i18n("Adjust brightness to the light around you.")
            enabled: panel.canChange && panel.reading.available && typeof panel.reading.brightness === "boolean"
            checked: panel.reading.brightness === true
            onToggled: panel.settings.setDisplayPreference("desktop.brightness", checked ? "on" : "off")
            Accessible.onPressAction: if (enabled) panel.settings.setDisplayPreference("desktop.brightness", checked ? "off" : "on")
            Accessible.onToggleAction: if (enabled) panel.settings.setDisplayPreference("desktop.brightness", checked ? "off" : "on")
        }
    }

    SettingsSection {
        visible: panel.shows("wireless")
        heading: i18n("Wireless display")
        FormCard.FormButtonDelegate {
            objectName: "announceMiracast"
            text: i18n("Make visible for 45 seconds and find sources")
            visible: panel.miracast.visibilityAvailable === true
            enabled: !backend.readOnly && !backend.simulation && !panel.miracast.sharing && !panel.miracast.scanning
            onClicked: panel.settings.findMiracastSources(true)
        }
        FormCard.FormButtonDelegate {
            objectName: "findMiracastSources"
            text: panel.miracast.scanning && panel.miracast.receiving
                ? i18n("Stop searching for sources") : i18n("Receive on this tablet")
            enabled: !backend.readOnly && !backend.simulation && !panel.miracast.sharing
                && (!panel.miracast.scanning || panel.miracast.receiving === true)
            onClicked: {
                if (panel.miracast.scanning)
                    panel.miracast.stop()
                else
                    panel.settings.findMiracastSources(false)
            }
        }
        SettingsNote {
            text: panel.miracast.receiving
                ? i18n("Start wireless display sharing on the other device, then select it here. Only accept devices you trust.")
                : i18n("The display uses the highest shared resolution up to your limit at 60 Hz. Black bars preserve the original proportions.")
        }
        FormCard.FormComboBoxDelegate {
            objectName: "miracastResolution"
            text: i18n("Maximum resolution")
            model: [i18n("Full HD · 1920 × 1080"), i18n("2K · 2560 × 1440"), i18n("4K · 3840 × 2160")]
            currentIndex: panel.miracast.maximumHeight === 2160 ? 2 : panel.miracast.maximumHeight === 1440 ? 1 : 0
            visible: !panel.miracast.receiving
            enabled: !backend.readOnly && !backend.simulation && !panel.miracast.sharing
            onActivated: index => panel.miracast.maximumHeight = [1080, 1440, 2160][index]
            displayMode: width < Kirigami.Units.gridUnit * 30
                ? FormCard.FormComboBoxDelegate.Dialog : FormCard.FormComboBoxDelegate.ComboBox
        }
        FormCard.FormComboBoxDelegate {
            id: wirelessMode
            objectName: "miracastMode"
            text: i18n("Sharing mode")
            model: [i18n("Mirror screen"), i18n("Extend desktop"), i18n("Share a window"), i18n("Share a media file")]
            currentIndex: 0
            visible: !panel.miracast.receiving && panel.miracast.receivers.length > 0
            enabled: !backend.readOnly && !backend.simulation && !panel.miracast.sharing
            displayMode: width < Kirigami.Units.gridUnit * 30
                ? FormCard.FormComboBoxDelegate.Dialog : FormCard.FormComboBoxDelegate.ComboBox
        }
        FormCard.FormButtonDelegate {
            objectName: "findMiracast"
            text: panel.miracast.scanning && !panel.miracast.receiving ? i18n("Stop searching") : i18n("Find Miracast displays")
            enabled: !backend.readOnly && !backend.simulation && !panel.miracast.sharing
                && !(panel.miracast.scanning && panel.miracast.receiving)
            onClicked: {
                if (panel.miracast.scanning)
                    panel.miracast.stop()
                else
                    panel.settings.findMiracast()
            }
        }
        SettingsNote {
            visible: text.length > 0
            text: !panel.miracast.scanning ? panel.miracast.status : panel.miracast.receiving
                ? i18n("Searching for Miracast sources…") : i18n("Searching for wireless displays…")
        }
        Repeater {
            model: panel.miracast.receivers
            delegate: FormCard.FormButtonDelegate {
                objectName: "miracastReceiver"
                required property var modelData
                text: modelData.name
                enabled: !backend.readOnly && !backend.simulation && !panel.miracast.sharing
                onClicked: {
                    if (panel.miracast.receiving)
                        panel.settings.connectMiracast(modelData.path, "sink")
                    else if (wirelessMode.currentIndex === 3) {
                        wirelessVideo.peer = modelData.path
                        wirelessVideo.open()
                    } else
                        panel.settings.connectMiracast(modelData.path, ["mirror", "extend", "window"][wirelessMode.currentIndex])
                }
            }
        }
        FormCard.FormButtonDelegate {
            objectName: "disconnectMiracast"
            visible: panel.miracast.sharing
            text: panel.miracast.androidAutoActive ? i18n("Close Android Auto") : i18n("Disconnect wireless display")
            onClicked: panel.miracast.disconnectReceiver()
        }
        FormCard.FormButtonDelegate {
            objectName: "androidAuto"
            text: i18n("Open Android Auto")
            enabled: panel.miracast.androidAutoAvailable === true && !panel.miracast.sharing
                && !panel.miracast.scanning && !backend.simulation && !backend.readOnly
            onClicked: panel.settings.startAndroidAuto()
        }
        SettingsNote {
            visible: panel.miracast.androidAutoAvailable !== true
            text: i18n("Android Auto requires the OpenAuto receiver on this tablet.")
        }
    }

    SettingsSection {
        visible: panel.sectionId === "touch" || (!panel.sectionId && panel.reading.wetTouchAvailable === true)
        heading: i18n("Touchscreen")
        SettingsNote {
            visible: panel.reading.wetTouchAvailable !== true
            text: panel.settings.busy ? i18n("Reading…") : i18n("The wet touch filter is unavailable on this device.")
        }
        FormCard.FormSwitchDelegate {
            visible: panel.reading.wetTouchAvailable === true
            objectName: "wetTouchFilter"
            text: i18n("Wet touch filter")
            description: i18n("Reduce accidental touches when the screen is wet.")
            enabled: panel.canChange && panel.reading.wetTouchAvailable === true
            checked: panel.reading.wetTouchEnabled === true
            onToggled: if (enabled) panel.settings.setDisplayPreference("touch.wet-filter", checked ? "1" : "0")
            Accessible.onPressAction: if (enabled) panel.settings.setDisplayPreference("touch.wet-filter", checked ? "0" : "1")
            Accessible.onToggleAction: if (enabled) panel.settings.setDisplayPreference("touch.wet-filter", checked ? "0" : "1")
        }
    }

    SettingsSection {
        visible: panel.shows("refresh")
        heading: i18n("Orientation and refresh rate")
        FormCard.FormSwitchDelegate {
            objectName: "saverRefresh60"
            readonly property var stateMap: panel.settings.screenMotion ?? ({})
            text: i18n("Use 60 Hz in Power Saver")
            description: i18n("Restore the previous refresh rate when you leave Power Saver.")
            enabled: panel.canChange && stateMap.ready === true && !stateMap.busy
            checked: stateMap.saver60 === true
            onToggled: {
                panel.settings.setMotion("saver60", checked)
                checked = Qt.binding(() => stateMap.saver60 === true)
            }
        }
        SafeText {
            text: panel.settings.screenMotion?.error || ""
            visible: text.length > 0
        }
        FormCard.FormComboBoxDelegate {
            id: rotationPolicy
            objectName: "rotationPolicy"
            readonly property var policies: ["always", "inTabletMode", "never"]
            readonly property var values: ["on", "tablet", "off"]
            readonly property int reportedIndex: policies.indexOf(panel.reading.rotationPolicy)
            text: i18n("Automatic rotation")
            model: [i18n("Always"), i18n("Only in tablet mode"), i18n("Never")]
            currentIndex: reportedIndex
            displayText: reportedIndex >= 0 ? model[reportedIndex] : ""
            visible: panel.reading.tabletRotationSupported === true
            enabled: visible && panel.canChange && panel.reading.available && reportedIndex >= 0
            displayMode: width < Kirigami.Units.gridUnit * 30
                ? FormCard.FormComboBoxDelegate.Dialog : FormCard.FormComboBoxDelegate.ComboBox
            onActivated: index => {
                const value = values[index]
                if (enabled && value !== undefined && index !== reportedIndex)
                    panel.settings.setDisplayPreference("desktop.rotation", value)
            }
        }
        FormCard.FormSwitchDelegate {
            objectName: "rotationLegacy"
            text: i18n("Automatic rotation")
            description: panel.reading.rotationPolicy === "inTabletMode"
                ? i18n("KDE currently rotates the screen only in tablet mode.")
                : i18n("Rotate the display when you turn the tablet.")
            visible: !rotationPolicy.visible
            enabled: visible && panel.canChange && panel.reading.available && typeof panel.reading.rotation === "boolean"
            checked: panel.reading.rotation === true
            onToggled: panel.settings.setDisplayPreference("desktop.rotation", checked ? "on" : "off")
            Accessible.onPressAction: if (enabled) panel.settings.setDisplayPreference("desktop.rotation", checked ? "off" : "on")
            Accessible.onToggleAction: if (enabled) panel.settings.setDisplayPreference("desktop.rotation", checked ? "off" : "on")
        }
        FormCard.FormButtonDelegate {
            text: i18n("Minimum variable refresh rate")
            description: i18n("The current display driver applies the saved minimum on the next boot.")
            enabled: !backend.readOnly && (panel.settings.topic.changes || []).some(item => item.id === "display.vrr-set")
            onClicked: panel.appWindow.openGuide("display.vrr-set")
        }
    }

    SettingsSection {
        visible: panel.shows("video") && (panel.sectionId === "video" || panel.videoRefresh.available === true
                 || panel.videoRefresh.busy === true || !!panel.videoRefresh.error)
        heading: i18n("Video playback")
        SettingsNote {
            visible: !panel.videoRefresh.available && !panel.videoRefresh.busy && !panel.videoRefresh.error
            text: i18n("Playback with matched refresh rate is unavailable.")
        }
        FormCard.FormButtonDelegate {
            objectName: "playVideoWithMatchedRefresh"
            text: panel.videoQueue.length ? i18n("Play queued videos with matched refresh rate")
                                          : i18n("Play video with matched refresh rate")
            description: i18n("Playback restores the previous refresh rate when it ends.")
            enabled: panel.videoRefreshReady
            visible: panel.videoRefresh.available === true || panel.videoRefresh.busy === true
            onClicked: {
                if (panel.videoQueue.length) {
                    panel.settings.playVideosWithMatchedRefresh(panel.videoQueue)
                } else {
                    refreshVideoPicker.addToQueue = false
                    refreshVideoPicker.open()
                }
            }
        }
        FormCard.FormButtonDelegate {
            objectName: "addVideoToQueue"
            text: i18n("Add video to playback queue")
            enabled: panel.videoRefreshReady
            visible: panel.videoRefresh.available === true || panel.videoRefresh.busy === true
            onClicked: {
                refreshVideoPicker.addToQueue = true
                refreshVideoPicker.open()
            }
        }
        Repeater {
            model: panel.videoQueue
            delegate: FormCard.FormButtonDelegate {
                id: queuedVideo
                required property url modelData
                required property int index
                objectName: "removeQueuedVideo" + index
                text: i18n("Remove %1 from queue", panel.settings.localPath(modelData).split("/").pop())
                enabled: panel.videoRefreshReady
                visible: panel.videoRefresh.available === true || panel.videoRefresh.busy === true
                onClicked: panel.videoQueue = panel.videoQueue.filter((file, position) => position !== queuedVideo.index)
            }
        }
        SettingsNote {
            visible: panel.videoRefresh.busy || text.length > 0
            text: panel.videoRefresh.error || (panel.videoRefresh.busy ? i18n("Waiting for video playback to finish…") : "")
        }
    }

    SettingsSection {
        visible: panel.shows("performance")
        heading: i18n("Display performance")
        FormCard.FormSwitchDelegate {
            objectName: "displayOverlay"
            text: i18n("FPS and refresh overlay")
            description: i18n("Show KWin frame rate and measured DPU refresh over other windows.")
            checked: panel.reading.overlayActive === true
            enabled: panel.canChange && panel.reading.overlayAvailable === true && !panel.reading.overlayPending
            onToggled: panel.settings.setDisplayOverlay(checked)
        }
        SettingsNote {
            visible: !panel.reading.overlayAvailable
            text: i18n("The floating display monitor is available in Plasma Wayland.")
        }
        FormCard.FormButtonDelegate {
            objectName: "readDisplayResources"
            text: i18n("Read display engine resources")
            enabled: panel.canChange && !panel.settings.busy
            onClicked: panel.settings.readDisplayResources()
        }
        SettingsNote {
            visible: panel.settings.displayResources.read === true && !panel.settings.displayResources.available
            text: i18n("The display driver did not expose a resource map.")
        }
        Repeater {
            model: panel.settings.displayResources.available ? panel.settings.displayResources.resources : []
            delegate: SafeText {
                required property var modelData
                text: modelData.type === "dsc" ? i18n("DSC %1", modelData.index) : i18n("Layer mixer %1", modelData.index)
                description: modelData.occupied
                    ? (modelData.outputs.length ? modelData.outputs.map(name => panel.outputDescription(name)).join(", ") : modelData.crtc)
                    : i18n("Available")
            }
        }
    }

    SettingsSection {
        visible: panel.shows("color")
        heading: i18n("Ambient colour profiles")
        SettingsNote {
            visible: panel.profiles.length > 0
            text: i18n("Select a profile for the built-in display. The ambient sensor continues adjusting white balance when the driver can use it.")
        }
        Repeater {
            model: panel.profiles
            delegate: FormCard.FormButtonDelegate {
                required property var modelData
                objectName: "ambientProfile_" + modelData.id
                text: modelData.title
                description: panel.reading.ambientProfile === modelData.id ? i18n("Active in Plasma") : ""
                enabled: panel.canChange && !panel.reading.ambientReading
                onClicked: panel.settings.setDisplayPreference("display.ambient-color", modelData.id)
            }
        }
        SettingsNote {
            visible: panel.profiles.length === 0
            text: panel.settings.busy ? i18n("Reading the built-in display…")
                                      : i18n("The built-in display with active ambient white balance was not detected in this Plasma session.")
        }
        ColumnLayout {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            visible: panel.reading.whiteBalanceAvailable === true
            enabled: panel.canChange
            WhiteBalanceSlider {
                Layout.fillWidth: true
                title: i18n("Reduce red")
                amount: panel.redReduction
                onAdjusted: value => panel.redReduction = value
            }
            WhiteBalanceSlider {
                Layout.fillWidth: true
                title: i18n("Reduce blue")
                amount: panel.blueReduction
                onAdjusted: value => panel.blueReduction = value
            }
            Controls.Switch {
                text: i18n("Adjust white balance to ambient light")
                checked: panel.automaticWhiteBalance
                onToggled: panel.automaticWhiteBalance = checked
            }
            WhiteBalanceSlider {
                Layout.fillWidth: true
                title: i18n("Ambient adjustment strength")
                enabled: panel.automaticWhiteBalance
                amount: panel.whiteBalanceStrength
                onAdjusted: value => panel.whiteBalanceStrength = value
            }
            Controls.Button {
                text: i18n("Apply white balance")
                enabled: panel.whiteBalanceDraft !== panel.whiteBalanceKey
                onClicked: panel.settings.setDisplayPreference("display.white-balance", panel.whiteBalanceDraft)
            }
        }
    }

    SettingsSection {
        visible: panel.shows("performance")
        heading: i18n("Experiments")
        FormCard.FormSwitchDelegate {
            objectName: "dscSharing"
            text: i18n("Share DSC slots with DisplayPort when the cover is closed")
            description: i18n("Lets DisplayPort use the compression slots after the built-in display turns off. Saved for the next boot.")
            checked: panel.policy.dscEnabled === true
            enabled: panel.canChange && panel.policy.dscAvailable === true && !panel.policy.busy
            onToggled: panel.settings.setHardwarePolicy("dsc", checked)
        }
        SettingsNote {
            visible: panel.policy.dscPending || !panel.policy.dscAvailable || (panel.policy.error ?? "").length > 0
            text: panel.policy.error || (panel.policy.dscAvailable
                ? i18n("The saved setting will take effect after restarting.")
                : i18n("This kernel and Uke Control version do not expose the experiment control."))
        }
    }

    Kirigami.InlineMessage {
        Layout.fillWidth: true
        Layout.columnSpan: panel.columns
        visible: text.length > 0
        text: panel.reading.message || ""
    }
}
