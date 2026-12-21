pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Controls.Drawer {
    id: settings

    required property var preferences
    signal changed(string preference, var value)

    objectName: "keyboard-settings-popup"
    edge: Qt.RightEdge
    dragMargin: 0
    implicitWidth: 454
    width: Math.min(implicitWidth, parent.width * 0.9)
    height: parent.height
    popupType: Controls.Popup.Item
    focus: false
    modal: true
    closePolicy: Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutside
    padding: Kirigami.Units.largeSpacing
    SystemPalette { id: systemColors }
    palette.window: parent?.palette.window ?? systemColors.window
    palette.windowText: parent?.palette.windowText ?? systemColors.windowText
    palette.button: parent?.palette.button ?? systemColors.button
    palette.buttonText: parent?.palette.buttonText ?? systemColors.buttonText
    palette.text: parent?.palette.text ?? systemColors.text
    palette.base: parent?.palette.base ?? systemColors.base
    palette.alternateBase: parent?.palette.alternateBase ?? systemColors.alternateBase
    palette.highlight: parent?.palette.highlight ?? systemColors.highlight
    palette.highlightedText: parent?.palette.highlightedText ?? systemColors.highlightedText
    background: Rectangle { color: settings.palette.window }

    component Section: ColumnLayout {
        required property string title
        required property string symbol
        Layout.fillWidth: true
        spacing: Kirigami.Units.smallSpacing
        Rectangle {
            id: heading
            Layout.fillWidth: true
            implicitHeight: 36
            color: Qt.alpha(settings.palette.highlight, 0.12)
            radius: Kirigami.Units.cornerRadius
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: Kirigami.Units.largeSpacing
                anchors.rightMargin: Kirigami.Units.largeSpacing
                Kirigami.Icon {
                    source: heading.parent.symbol
                    color: settings.palette.highlight
                    isMask: true
                    implicitWidth: 18
                    implicitHeight: 18
                }
                Controls.Label {
                    text: heading.parent.title
                    Layout.fillWidth: true
                    font.bold: true
                    color: settings.palette.windowText
                }
            }
        }
    }
    contentItem: ColumnLayout {
        spacing: Kirigami.Units.smallSpacing
        RowLayout {
            Layout.fillWidth: true
            Controls.ToolButton {
                icon.name: "window-close"
                Accessible.name: qsTr("Close settings")
                focusPolicy: Qt.NoFocus
                onClicked: settings.close()
            }
            Controls.Label {
                Layout.fillWidth: true
                font.bold: true
                font.pointSize: Kirigami.Theme.defaultFont.pointSize + 2
                text: qsTr("Keyboard settings")
            }
        }
        Controls.ScrollView {
            id: scroll
            objectName: "settings-scroll"
            Layout.fillWidth: true
            Layout.fillHeight: true
            contentWidth: availableWidth
            clip: true
            Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff
            ColumnLayout {
                id: options
                width: scroll.availableWidth - Kirigami.Units.largeSpacing
                x: Kirigami.Units.smallSpacing
                spacing: Kirigami.Units.largeSpacing

                Section {
                    title: qsTr("Display")
                    symbol: "video-display"
                    RowLayout {
                        visible: !settings.preferences.actionDeck?.padOnly && !settings.preferences.actionDeck?.compactPad
                        Layout.fillWidth: true
                        Controls.Label {
                            id: heightLabel
                            text: settings.preferences.staticMode ? qsTr("Keyboard share") : qsTr("Height")
                        }
                        Controls.Slider {
                            id: sizeSlider
                            objectName: "keyboard-height"
                            Layout.fillWidth: true
                            Layout.minimumWidth: 48
                            focusPolicy: Qt.NoFocus
                            Accessible.name: heightLabel.text
                            readonly property string setting: settings.preferences.staticMode ? "staticPercent"
                                : settings.preferences.floatingOpen ? "floatPercent" : "dockPercent"
                            from: settings.preferences.staticMode ? 40 : settings.preferences.floatingOpen ? 30 : 20
                            to: settings.preferences.staticMode ? 70 : settings.preferences.floatingOpen ? 65 : 50
                            stepSize: 1
                            snapMode: Controls.Slider.SnapAlways
                            value: Math.max(from, Math.min(to, settings.preferences[setting]))
                            onMoved: settings.changed(setting, Math.round(value))
                        }
                        Controls.Label { text: qsTr("%1%").arg(Math.round(sizeSlider.value)) }
                    }
                    RowLayout {
                        visible: settings.preferences.staticMode
                        enabled: settings.preferences.panelLight > 0
                        Layout.fillWidth: true
                        Controls.Label {
                            id: brightnessLabel
                            text: qsTr("Tablet brightness")
                        }
                        Controls.Slider {
                            id: brightnessSlider
                            objectName: "static-brightness"
                            Layout.fillWidth: true
                            Layout.minimumWidth: 48
                            focusPolicy: Qt.NoFocus
                            Accessible.name: brightnessLabel.text
                            from: 1
                            to: 100
                            stepSize: 1
                            value: settings.preferences.panelLight || 1
                            onMoved: if (!lightDelay.running) lightDelay.start()
                            onPressedChanged: if (!pressed && lightDelay.running) lightDelay.commit()
                            Timer {
                                id: lightDelay
                                interval: 70
                                function commit() {
                                    stop()
                                    settings.preferences.adjustLight(Math.round(brightnessSlider.value))
                                }
                                onTriggered: commit()
                            }
                        }
                        Controls.ToolButton {
                            objectName: "static-automatic-brightness"
                            text: qsTr("Auto")
                            Accessible.name: qsTr("Automatic brightness")
                            checkable: true
                            checked: !!settings.preferences.staticAutomatic
                            onClicked: settings.preferences.adjustLight(checked ? 0 : settings.preferences.panelLight)
                        }
                    }
                    Controls.Label {
                        visible: settings.preferences.staticMode && (settings.preferences.lightFailure || !settings.preferences.panelLight)
                        text: qsTr("Tablet brightness control is unavailable.")
                        wrapMode: Text.Wrap
                        Layout.fillWidth: true
                    }
                    RowLayout {
                        visible: settings.preferences.staticMode
                        Controls.Label { text: qsTr("Key label size") }
                        Controls.ComboBox {
                            Layout.fillWidth: true
                            objectName: "static-label-size"
                            model: [qsTr("Small"), qsTr("Medium"), qsTr("Large")]
                            currentIndex: settings.preferences.staticLetterSize
                            onActivated: index => settings.changed("staticLetterSize", index)
                        }
                    }
                    RowLayout {
                        visible: settings.preferences.staticMode
                        Controls.Label {
                            id: refreshLabel
                            Layout.fillWidth: true
                            text: qsTr("Tablet refresh rate")
                        }
                        Controls.ComboBox {
                            objectName: "static-refresh"
                            Accessible.name: refreshLabel.text
                            readonly property var rates: [30, 48, 60, 90].filter((r, i) => settings.preferences.refreshMask & (1 << i))
                            model: rates.map(hz => hz + " Hz")
                            currentIndex: rates.indexOf(settings.preferences.panelRate)
                            displayText: currentIndex >= 0 ? currentText : (settings.preferences.panelRate ? settings.preferences.panelRate + " Hz" : "—")
                            enabled: count > 0
                            onActivated: index => settings.preferences.chooseRate(rates[index])
                        }
                    }
                    RowLayout {
                        visible: settings.preferences.staticMode
                        Controls.Label { text: qsTr("Theme"); Layout.fillWidth: true }
                        Controls.ComboBox {
                            objectName: "static-theme"
                            model: [qsTr("Follow system"), qsTr("Light"), qsTr("Dark")]
                            currentIndex: settings.preferences.staticTheme ?? 0
                            onActivated: index => settings.changed("staticTheme", index)
                        }
                    }
                    PreferenceSwitch { text: qsTr("Blur background"); name: "blurBackground" }
                    PreferenceSwitch { visible: settings.preferences.staticMode; text: qsTr("Screen protection"); name: "staticProtection" }
                    Controls.Label {
                        visible: settings.preferences.staticMode && !!settings.preferences.staticProtection
                        Layout.fillWidth: true
                        wrapMode: Text.Wrap
                        text: qsTr("Dim and shift keys after two minutes of inactivity.")
                    }
                    OpacitySlider { visible: !!settings.preferences.blurBackground; label: qsTr("Blur background opacity"); name: "backgroundOpacity" }
                    OpacitySlider { visible: !!settings.preferences.blurBackground; label: qsTr("Blurred key opacity"); name: "keyOpacity" }
                }
                Section {
                    title: qsTr("Keyboard and touchpad")
                    symbol: "input-touchpad"
                    visible: !settings.preferences.floatingOpen
                    Controls.ItemDelegate {
                        objectName: "enter-static-keyboard"
                        Layout.fillWidth: true
                        visible: !!settings.preferences.staticAvailable && !settings.preferences.staticMode
                        text: qsTr("Static keyboard")
                        icon.name: "input-touchpad"
                        onClicked: settings.preferences.requestStatic()
                    }
                    PreferenceSwitch { text: qsTr("Shrink touchpad when a mouse is connected"); name: "shrinkWithMouse" }
                    PreferenceSwitch { text: qsTr("Use full touchpad with a physical keyboard"); name: "padWithKeyboard" }
                    Controls.ItemDelegate {
                        id: desktop
                        objectName: "desktop-preferences"
                        Layout.fillWidth: true
                        visible: settings.preferences.staticMode && !!settings.preferences.actionDeck
                        text: qsTr("PC keyboard and touchpad")
                        icon.name: checked ? "arrow-down" : "arrow-right"
                        checkable: true
                    }
                    Loader {
                        Layout.fillWidth: true
                        visible: active
                        active: desktop.visible && desktop.checked && settings.visible
                        sourceComponent: DesktopSettings { deck: settings.preferences.actionDeck }
                    }
                    Controls.ItemDelegate {
                        id: customize
                        objectName: "customize-actions"
                        Layout.fillWidth: true
                        visible: settings.preferences.staticMode && !!settings.preferences.actionDeck
                        text: qsTr("Fn and side buttons")
                        icon.name: checked ? "arrow-down" : "arrow-right"
                        checkable: true
                    }
                    Loader {
                        Layout.fillWidth: true
                        visible: active
                        active: customize.visible && customize.checked && settings.visible
                        sourceComponent: ActionEditor { deck: settings.preferences.actionDeck }
                    }
                }
                Section {
                    title: qsTr("Indicators and media")
                    symbol: "media-playback-start"
                    PreferenceSwitch { text: qsTr("Show status indicators"); name: "showIndicators" }
                    ColumnLayout {
                        visible: settings.preferences.showIndicators
                        PreferenceSwitch { text: qsTr("Wi-Fi"); name: "statusWifi" }
                        PreferenceSwitch { text: qsTr("Bluetooth"); name: "statusBluetooth" }
                        PreferenceSwitch { text: qsTr("Sound"); name: "statusAudio" }
                    }
                    PreferenceSwitch { visible: settings.preferences.staticMode; text: qsTr("Media controls"); name: "showMedia" }
                    ColumnLayout {
                        visible: settings.preferences.staticMode && !!settings.preferences.showMedia
                        PreferenceSwitch { text: qsTr("Track title"); name: "mediaTitle" }
                        PreferenceSwitch { text: qsTr("Playback buttons"); name: "mediaButtons" }
                        PreferenceSwitch { text: qsTr("Seek bar"); name: "mediaSeek" }
                    }
                    PreferenceSwitch { visible: settings.preferences.staticMode; text: qsTr("Key sounds on tablet"); name: "staticSound" }
                    RowLayout {
                        visible: settings.preferences.staticMode && !!settings.preferences.staticSound
                        Controls.Label { text: qsTr("Key volume") }
                        Controls.Slider {
                            id: clickVolume
                            objectName: "static-volume"
                            Layout.fillWidth: true
                            from: 0
                            to: 100
                            stepSize: 1
                            value: settings.preferences.staticVolume ?? 35
                            Accessible.name: qsTr("Key volume")
                            onMoved: settings.preferences.staticVolume = Math.round(value)
                            onPressedChanged: if (!pressed && visible) settings.preferences.saveVolume(Math.round(value))
                        }
                        Controls.Label { text: qsTr("%1%").arg(Math.round(clickVolume.value)) }
                    }
                    Controls.Label {
                        visible: settings.preferences.staticMode && !!settings.preferences.staticSound && !settings.preferences.speakerReady
                        text: qsTr("Tablet speaker unavailable")
                    }
                }
                Section {
                    title: qsTr("Typing")
                    symbol: "input-keyboard"
                    PreferenceSwitch { text: qsTr("Correct touches between keys"); name: "touchCorrection" }
                    PreferenceSwitch { text: qsTr("Show Hunspell suggestions on the touch keyboard"); name: "showWordSuggestions" }
                    PreferenceSwitch { text: qsTr("Key preview"); name: "keyPreview" }
                    PreferenceSwitch { visible: !settings.preferences.staticMode; text: qsTr("Swipe down to hide"); name: "slideToHide" }
                    PreferenceSwitch { text: qsTr("Show arrow keys"); name: "showArrows" }
                    PreferenceSwitch { text: qsTr("Show Tab key in normal mode"); name: "showTab" }
                    PreferenceSwitch { text: qsTr("Show Ctrl and Alt"); name: "showModifiers" }
                    PreferenceSwitch { text: qsTr("Show number row"); name: "showNumbers" }
                    PreferenceSwitch {
                        text: qsTr("Show Home and End on number row")
                        name: "showHomeEnd"
                        enabled: settings.preferences.showNumbers
                    }
                    PreferenceSwitch { text: qsTr("Show alternate characters in key corners"); name: "showAlternativeHints" }
                    PreferenceSwitch { text: qsTr("Replace language key with emoji"); name: "emojiKey" }
                }
            }
        }
    }

    component PreferenceSwitch: Controls.SwitchDelegate {
        required property string name
        objectName: "keyboard-setting-" + name
        Layout.fillWidth: true
        focusPolicy: Qt.NoFocus
        checked: !!settings.preferences[name]
        onCheckedChanged: {
            const saved = settings.preferences?.[name]
            if (saved !== undefined && checked !== !!saved)
                settings.changed(name, checked)
        }
    }

    component OpacitySlider: RowLayout {
        id: row
        required property string label
        required property string name
        Layout.fillWidth: true

        Controls.Label {
            Layout.preferredWidth: settings.availableWidth * 0.43
            text: row.label
            wrapMode: Text.Wrap
        }
        Controls.Slider {
            id: slider
            objectName: "keyboard-setting-" + row.name
            Layout.fillWidth: true
            focusPolicy: Qt.NoFocus
            Accessible.name: row.label
            from: 10
            to: 100
            stepSize: 10
            snapMode: Controls.Slider.SnapAlways
            value: settings.preferences[row.name]
            onMoved: settings.changed(row.name, Math.round(value))
        }
        Controls.Label {
            Layout.preferredWidth: implicitWidth
            text: qsTr("%1%").arg(Math.round(slider.value))
        }
    }
}
