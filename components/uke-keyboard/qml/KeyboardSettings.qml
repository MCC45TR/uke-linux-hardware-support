pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import "Preferences.js" as Preferences

Controls.ApplicationWindow {
    id: settings
    required property var backend
    title: qsTr("Uke Keyboard Settings")
    visible: true
    width: 900
    height: 660
    minimumWidth: 320
    minimumHeight: 300
    readonly property int unit: Kirigami.Units.gridUnit
    readonly property bool compact: width < 40 * unit
    readonly property var sections: [
        ["typing", qsTr("Typing"), "input-keyboard"],
        ["display", qsTr("Display"), "video-display"],
        ["desktop", qsTr("PC keyboard and touchpad"), "input-touchpad"],
        ["actions", qsTr("Fn and side buttons"), "preferences-desktop-keyboard-shortcuts"],
        ["static", qsTr("Static keyboard"), "computer-laptop"],
        ["media", qsTr("Indicators and media"), "media-playback-start"]
    ]
    property int section: 0
    readonly property string page: sections[section][0]
    property var values: Preferences.appearance((key, fallback) => fallback)
    property var desktop: Preferences.desktop({})
    property bool staticAvailable: false
    property bool staticMode: false
    property int panelLight: 0
    property bool lightFailure: false
    property int refreshMask: 0
    property int panelRate: 0
    property bool speakerReady: false

    function load() {
        const saved = backend.read(false)
        values = Preferences.appearance((key, fallback) => saved[key] ?? fallback)
        desktop = Preferences.desktop(backend.read(true))
    }
    function save(changes, pc = false) {
        error.text = qsTr("Could not save the keyboard setting.")
        error.visible = !backend.save(pc, changes)
        load()
    }
    function change(key, value) {
        if (values[key] !== value)
            save({[key]: value})
    }
    function refresh() {
        load()
        backend.refresh()
    }
    Component.onCompleted: refresh()
    onActiveChanged: if (active && backend) refresh()
    onSectionChanged: {
        const view = scroll.contentItem as Flickable
        if (view)
            view.contentY = view.originY
    }
    Shortcut { sequences: [StandardKey.Close]; onActivated: settings.close() }

    Connections {
        target: settings.backend
        function onActivated(name) {
            const index = settings.sections.findIndex(section => section[0] === name)
            if (index >= 0)
                settings.section = index
            if (settings.visibility === Window.Minimized)
                settings.showNormal()
            else if (!settings.visible)
                settings.show()
            settings.requestActivate()
            settings.refresh()
        }
        function onRequestFailed() {
            error.text = qsTr("Could not start the static keyboard.")
            error.visible = true
        }
        function onPanelState(available, active, light, failed, mask, rate, speaker) {
            settings.staticAvailable = available
            settings.staticMode = active
            settings.panelLight = light
            if (failed && !settings.lightFailure)
                settings.load()
            settings.lightFailure = failed
            settings.refreshMask = mask
            settings.panelRate = rate
            settings.speakerReady = speaker
        }
    }

    component Toggle: SettingsSwitch {
        required property string name
        objectName: "keyboard-setting-" + name
        checked: !!settings.values[name]
        onToggled: {
            if (name === "staticAutomatic" && !checked)
                settings.save({staticAutomatic: false, staticBrightness: settings.panelLight})
            else
                settings.change(name, checked)
        }
    }
    component Scale: SettingsSlider {
        required property string name
        objectName: "keyboard-setting-" + name
        current: settings.values[name]
        onApplied: number => settings.change(name, number)
    }
    component Choice: ColumnLayout {
        id: choice
        required property string name
        required property string label
        required property var choices
        property int index: settings.values[name]
        signal selected(int index)
        Layout.fillWidth: true
        Controls.Label { text: choice.label; wrapMode: Text.Wrap; Layout.fillWidth: true }
        Controls.ComboBox {
            objectName: "keyboard-setting-" + choice.name
            Layout.fillWidth: true
            Accessible.name: choice.label
            model: choice.choices
            currentIndex: choice.index
            onActivated: index => choice.selected(index)
        }
    }

    RowLayout {
        anchors.fill: parent
        spacing: 0
        Controls.Pane {
            visible: !settings.compact
            Layout.fillHeight: true
            Layout.preferredWidth: 14 * settings.unit
            padding: Kirigami.Units.smallSpacing
            Kirigami.Theme.colorSet: Kirigami.Theme.View
            Kirigami.Theme.inherit: false
            background: Rectangle { color: Kirigami.Theme.backgroundColor }
            Controls.ScrollView {
                anchors.fill: parent
                contentWidth: availableWidth
                clip: true
                Column {
                    width: parent.width
                    Repeater {
                        model: settings.sections
                        Controls.ItemDelegate {
                            id: entry
                            required property int index
                            required property var modelData
                            objectName: "section-" + modelData[0]
                            width: parent.width
                            height: Math.max(implicitHeight, 2.4 * settings.unit)
                            highlighted: index === settings.section
                            icon.name: modelData[2]
                            text: modelData[1]
                            onClicked: settings.section = index
                            contentItem: RowLayout {
                                Kirigami.Icon {
                                    source: entry.icon.name
                                    implicitWidth: Kirigami.Units.iconSizes.smallMedium
                                    implicitHeight: implicitWidth
                                    selected: entry.highlighted
                                }
                                Controls.Label {
                                    text: entry.text
                                    color: entry.highlighted ? entry.palette.highlightedText : entry.palette.text
                                    wrapMode: Text.Wrap
                                    Layout.fillWidth: true
                                }
                            }
                        }
                    }
                }
            }
        }
        Kirigami.Separator { visible: !settings.compact; Layout.fillHeight: true }
        ColumnLayout {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.fillHeight: true
            Layout.margins: Kirigami.Units.largeSpacing
            Kirigami.Heading {
                Layout.fillWidth: true
                visible: !settings.compact
                level: 1
                text: settings.sections[settings.section][1]
                wrapMode: Text.Wrap
            }
            Controls.ComboBox {
                objectName: "section-picker"
                visible: settings.compact
                Layout.fillWidth: true
                Accessible.name: settings.title
                model: settings.sections.map(section => section[1])
                currentIndex: settings.section
                onActivated: index => settings.section = index
            }
            Kirigami.InlineMessage {
                id: error
                objectName: "save-error"
                Layout.fillWidth: true
                type: Kirigami.MessageType.Error
                visible: false
                showCloseButton: true
            }
            Controls.ScrollView {
                id: scroll
                objectName: "settings-scroll"
                clip: true
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.minimumWidth: 0
                contentWidth: availableWidth
                Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff
                ColumnLayout {
                    width: scroll.availableWidth - Kirigami.Units.largeSpacing
                    spacing: Kirigami.Units.smallSpacing
                    ColumnLayout {
                        visible: settings.page === "typing"
                        spacing: 0
                        Toggle { text: qsTr("Dynamic key boundaries"); name: "touchCorrection" }
                        Toggle {
                            text: qsTr("Adapt to my grip using the SAR sensor")
                            name: "sarGrip"
                            visible: !!settings.backend?.supportsGrip
                            enabled: settings.values.touchCorrection
                        }
                        Controls.Label {
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            wrapMode: Text.Wrap
                            visible: settings.values.touchCorrection
                            text: qsTr("Learns from steady taps without saving text. Turn off dynamic boundaries to clear the profile.")
                        }
                        Kirigami.Separator { Layout.fillWidth: true }
                        Toggle { text: qsTr("Show Hunspell suggestions on the touch keyboard"); name: "showWordSuggestions" }
                        Toggle { text: qsTr("Key preview"); name: "keyPreview" }
                        Toggle { text: qsTr("Swipe down to hide"); name: "slideToHide" }
                        Toggle { text: qsTr("Show arrow keys"); name: "showArrows" }
                        Toggle { text: qsTr("Show Tab key in normal mode"); name: "showTab" }
                        Toggle { text: qsTr("Show Ctrl and Alt"); name: "showModifiers" }
                        Toggle { text: qsTr("Hold space and slide up or down to move between lines"); name: "verticalSpaceCursor" }
                        Toggle { text: qsTr("Swipe left on Backspace to delete words"); name: "swipeToErase" }
                        Toggle { text: qsTr("Show number row"); name: "showNumbers" }
                        Toggle {
                            text: qsTr("Show Home and End on number row")
                            name: "showHomeEnd"
                            enabled: settings.values.showNumbers
                        }
                        Toggle { text: qsTr("Show alternate characters in key corners"); name: "showAlternativeHints" }
                        Toggle { text: qsTr("Replace language key with emoji"); name: "emojiKey" }
                        Toggle { name: "tabletLayout"; text: qsTr("Split keyboard") }
                    }
                    ColumnLayout {
                        visible: settings.page === "display"
                        Scale { name: "dockPercent"; label: qsTr("Docked keyboard height"); low: 20; high: 50 }
                        Scale { name: "floatPercent"; label: qsTr("Floating keyboard height"); low: 30; high: 65 }
                        Toggle { name: "blurBackground"; text: qsTr("Blur background") }
                        Scale {
                            visible: settings.values.blurBackground
                            name: "backgroundOpacity"; label: qsTr("Blur background opacity"); low: 10; high: 100; step: 10
                        }
                        Scale {
                            visible: settings.values.blurBackground
                            name: "keyOpacity"; label: qsTr("Blurred key opacity"); low: 10; high: 100; step: 10
                        }
                    }
                    Loader {
                        Layout.fillWidth: true
                        active: settings.page === "desktop"
                        visible: active
                        sourceComponent: DesktopSettings {
                            preferences: settings.desktop
                            onEdited: changes => settings.save(changes, true)
                        }
                    }
                    Loader {
                        Layout.fillWidth: true
                        active: settings.page === "actions"
                        visible: active
                        sourceComponent: ActionEditor {
                            deck: DesktopActions {
                                actionSlots: settings.desktop.actionSlots
                                onSaveAssignments: names => settings.save({actionSlots: names}, true)
                            }
                        }
                    }
                    ColumnLayout {
                        visible: settings.page === "static"
                        Controls.Button {
                            objectName: "enter-static-keyboard"
                            visible: settings.staticAvailable && !settings.staticMode
                            text: qsTr("Start static keyboard")
                            icon.name: "input-touchpad"
                            onClicked: settings.backend.requestStatic()
                        }
                        Scale { name: "staticPercent"; label: qsTr("Keyboard share"); low: 40; high: 70 }
                        Toggle { name: "staticTouch"; text: qsTr("Use touch layout") }
                        Toggle { name: "shrinkWithMouse"; text: qsTr("Shrink touchpad when a mouse is connected") }
                        Toggle { name: "padWithKeyboard"; text: qsTr("Use full touchpad with a physical keyboard") }
                        Choice {
                            name: "staticLetterSize"; label: qsTr("Key label size")
                            choices: [qsTr("Small"), qsTr("Medium"), qsTr("Large")]
                            onSelected: index => settings.change(name, index)
                        }
                        Choice {
                            name: "staticTheme"; label: qsTr("Theme")
                            choices: [qsTr("Follow system"), qsTr("Light"), qsTr("Dark")]
                            onSelected: index => settings.change(name, index)
                        }
                        Toggle { text: qsTr("Screen protection"); name: "staticProtection" }
                        Controls.Label {
                            visible: settings.values.staticProtection
                            Layout.fillWidth: true
                            wrapMode: Text.Wrap
                            text: qsTr("Dim and shift keys after two minutes of inactivity.")
                        }
                        Toggle { text: qsTr("Key sounds on tablet"); name: "staticSound" }
                        Scale {
                            visible: settings.values.staticSound
                            name: "staticVolume"; label: qsTr("Key volume"); low: 0; high: 100
                        }
                        Controls.Label {
                            visible: settings.staticMode && settings.values.staticSound && !settings.speakerReady
                            text: qsTr("Tablet speaker unavailable")
                        }
                        Kirigami.Separator { Layout.fillWidth: true }
                        Controls.Label {
                            Layout.fillWidth: true
                            wrapMode: Text.Wrap
                            visible: !settings.staticMode
                            text: qsTr("Brightness and refresh rate are available while the static keyboard is active.")
                        }
                        ColumnLayout {
                            visible: settings.staticMode
                            Toggle {
                                name: "staticAutomatic"
                                text: qsTr("Automatic brightness")
                                enabled: settings.panelLight > 0
                            }
                            Scale {
                                enabled: settings.panelLight > 0 && !settings.values.staticAutomatic
                                name: "staticBrightness"; label: qsTr("Tablet brightness"); low: 1; high: 100
                                current: settings.panelLight || 1
                            }
                            Controls.Label {
                                visible: settings.lightFailure || !settings.panelLight
                                text: qsTr("Tablet brightness control is unavailable.")
                                wrapMode: Text.Wrap
                                Layout.fillWidth: true
                            }
                            Choice {
                                name: "staticRefresh"; label: qsTr("Tablet refresh rate")
                                readonly property var rates: [30, 48, 60, 90].filter((r, i) => settings.refreshMask & (1 << i))
                                choices: rates.map(hz => hz + " Hz")
                                index: rates.indexOf(settings.panelRate)
                                enabled: rates.length > 0
                                onSelected: index => settings.change(name, rates[index])
                            }
                        }
                    }
                    ColumnLayout {
                        visible: settings.page === "media"
                        Toggle { text: qsTr("Show status indicators"); name: "showIndicators" }
                        ColumnLayout {
                            visible: settings.values.showIndicators
                            Toggle { text: qsTr("Wi-Fi"); name: "statusWifi" }
                            Toggle { text: qsTr("Bluetooth"); name: "statusBluetooth" }
                            Toggle { text: qsTr("Sound"); name: "statusAudio" }
                        }
                        Toggle { text: qsTr("Media controls"); name: "showMedia" }
                        ColumnLayout {
                            visible: settings.values.showMedia
                            Toggle { text: qsTr("Track title"); name: "mediaTitle" }
                            Toggle { text: qsTr("Playback buttons"); name: "mediaButtons" }
                            Toggle { text: qsTr("Seek bar"); name: "mediaSeek" }
                        }
                    }
                }
            }
        }
    }
}
