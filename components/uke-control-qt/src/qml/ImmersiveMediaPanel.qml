// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Dialogs
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

SettingsSection {
    id: panel
    required property var settings
    required property bool readOnly
    readonly property var media: settings.immersiveMedia
    readonly property bool ready: !readOnly && !media.busy
    property bool sdr: false
    property bool headphones: false

    SettingsNote {
        text: i18n("Open a local file to check Dolby Vision frames and Dolby Atmos audio. Choices apply to this playback only.")
    }
    FileDialog {
        id: picker
        title: i18n("Choose local media")
        onAccepted: {
            panel.sdr = false
            panel.headphones = false
            panel.settings.inspectMedia(selectedFile)
        }
    }
    FormCard.FormButtonDelegate {
        objectName: "chooseMedia"
        text: picker.title
        description: panel.media.name
        icon.name: "document-open"
        enabled: panel.ready
        onClicked: picker.open()
    }
    SettingsNote {
        visible: text.length > 0
        text: panel.media.status
    }
    FormCard.FormComboBoxDelegate {
        objectName: "visionOutput"
        text: i18n("Dolby Vision output")
        visible: panel.media.vision
        enabled: panel.ready
        model: [i18n("Automatic display output"), i18n("Convert to SDR (BT.709)")]
        currentIndex: panel.sdr ? 1 : 0
        displayMode: width < Kirigami.Units.gridUnit * 30
            ? FormCard.FormComboBoxDelegate.Dialog : FormCard.FormComboBoxDelegate.ComboBox
        onActivated: index => panel.sdr = index === 1
    }
    FormCard.FormComboBoxDelegate {
        objectName: "atmosOutput"
        text: i18n("Dolby Atmos rendering")
        visible: panel.media.atmos
        enabled: panel.ready
        model: [i18n("Stereo speakers"), i18n("Binaural headphones")]
        currentIndex: panel.headphones ? 1 : 0
        displayMode: width < Kirigami.Units.gridUnit * 30
            ? FormCard.FormComboBoxDelegate.Dialog : FormCard.FormComboBoxDelegate.ComboBox
        onActivated: index => panel.headphones = index === 1
    }
    SettingsNote {
        visible: panel.media.atmos
        text: i18n("JOC audio plays through the current output without seeking. Connect headphones before choosing binaural audio.")
    }
    FormCard.FormButtonDelegate {
        objectName: "playMedia"
        text: i18n("Play in mpv")
        icon.name: "media-playback-start"
        enabled: panel.ready && (panel.media.vision || panel.media.atmos)
        onClicked: panel.settings.playMedia(panel.sdr, panel.headphones)
    }
    FormCard.FormButtonDelegate {
        objectName: "stopMedia"
        text: i18n("Stop media session")
        icon.name: "media-playback-stop"
        visible: panel.media.busy
        enabled: !panel.readOnly
        onClicked: panel.media.stop()
    }
}
