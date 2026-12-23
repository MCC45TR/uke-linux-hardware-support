// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

Kirigami.ScrollablePage {
    background: PageSurface { form: false }
    id: page
    objectName: "keyboardPage"
    title: i18n("Keyboard")
    property var preferences: ({})
    readonly property bool writable: !backend.readOnly && !backend.simulation

    function refresh() { preferences = backend.keyboardPreferences() }

    function apply(key, value) {
        if (!backend.setKeyboardPreference(key, value))
            formError.visible = true
        else
            formError.visible = false
        refresh()
    }

    function launch(action) {
        formError.visible = !backend.keyboardAction(action)
    }

    Component.onCompleted: refresh()
    Connections {
        target: page.Window.window
        function onActiveChanged() {
            if (page.visible && page.Window.window.active)
                page.refresh()
        }
    }

    component PreferenceSwitch: FormCard.FormSwitchDelegate {
        required property string preference
        objectName: "keyboard-" + preference
        checked: !!page.preferences[preference]
        enabled: page.writable
        onCheckedChanged: {
            const saved = page.preferences[preference]
            if (page.writable && saved !== undefined && checked !== !!saved)
                page.apply(preference, checked)
        }
    }

    component Percent: ColumnLayout {
        id: row
        required property string preference
        required property string title
        required property int low
        required property int high
        required property int increment
        required property int fallback
        enabled: page.writable
        Layout.fillWidth: true
        Layout.margins: Kirigami.Units.largeSpacing
        RowLayout {
            Layout.fillWidth: true
            Controls.Label { Layout.fillWidth: true; text: row.title; wrapMode: Text.Wrap }
            Controls.Label { text: Math.round(slider.valueAt(slider.position)) + "%" }
        }
        Controls.Slider {
            id: slider
            objectName: "keyboard-" + row.preference
            Layout.fillWidth: true
            Accessible.name: row.title
            from: row.low
            to: row.high
            stepSize: row.increment
            snapMode: Controls.Slider.SnapAlways
            live: false
            value: page.preferences[row.preference] ?? row.fallback
            onMoved: {
                if (!pressed && value !== page.preferences[row.preference])
                    page.apply(row.preference, Math.round(value))
            }
            onPressedChanged: if (!pressed) {
                // The handle may be released before the final moved signal.
                Qt.callLater(function() {
                    if (row.enabled && value !== page.preferences[row.preference])
                        page.apply(row.preference, Math.round(value))
                })
            }
        }
    }

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        Kirigami.InlineMessage {
            id: formError
            Layout.fillWidth: true
            visible: false
            type: Kirigami.MessageType.Error
            text: i18n("Could not apply the keyboard setting.")
        }

        SettingsSection {
            heading: i18n("Plasma settings")

            FormCard.FormButtonDelegate {
                text: i18n("Choose the virtual keyboard")
                enabled: page.writable
                onClicked: page.launch("provider")
            }
            FormCard.FormButtonDelegate {
                text: i18n("Choose on-screen keyboard languages")
                enabled: page.writable
                onClicked: page.launch("languages")
            }
            FormCard.FormDelegateSeparator {}
            GridLayout {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.margins: Kirigami.Units.largeSpacing
                columns: width >= modeLabel.implicitWidth + columnSpacing + modePicker.implicitWidth ? 2 : 1
                Controls.Label {
                    id: modeLabel
                    objectName: "keyboard-display-label"
                    Layout.fillWidth: true
                    text: i18n("Show the virtual keyboard")
                    wrapMode: Text.Wrap
                }
                Controls.ComboBox {
                    id: modePicker
                    objectName: "keyboard-display-mode"
                    Layout.fillWidth: parent.columns === 1
                    Layout.minimumWidth: 0
                    enabled: page.writable
                    Accessible.name: modeLabel.text
                    model: [i18n("Never"), i18n("Touch and tablet"), i18n("Touch, tablet and mouse")]
                    currentIndex: page.preferences.mode ?? 1
                    onActivated: index => page.apply("mode", index)
                }
            }
            PreferenceSwitch { text: i18n("Key sound"); preference: "soundEnabled" }
            PreferenceSwitch { text: i18n("Key vibration"); preference: "vibrationEnabled" }
            PreferenceSwitch { text: i18n("Keyboard navigation"); preference: "keyboardNavigationEnabled" }
            PreferenceSwitch { text: i18n("Automatic capitalization"); preference: "autoCapitalizationEnabled" }
            PreferenceSwitch { text: i18n("Show alternatives on hold"); preference: "diacriticsPopupEnabled" }
            GridLayout {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.margins: Kirigami.Units.largeSpacing
                columns: width >= delayLabel.implicitWidth + columnSpacing + delayPicker.implicitWidth ? 2 : 1
                Controls.Label {
                    id: delayLabel
                    objectName: "keyboard-delay-label"
                    Layout.fillWidth: true
                    text: i18n("Hold delay (ms)")
                    wrapMode: Text.Wrap
                }
                Controls.SpinBox {
                    id: delayPicker
                    objectName: "keyboard-hold-delay"
                    Layout.fillWidth: parent.columns === 1
                    Layout.minimumWidth: 0
                    enabled: page.writable && page.preferences.diacriticsPopupEnabled
                    Accessible.name: delayLabel.text
                    from: 100
                    to: 1500
                    stepSize: 50
                    value: page.preferences.diacriticsHoldThresholdMs ?? 600
                    onValueModified: page.apply("diacriticsHoldThresholdMs", value)
                }
            }
        }

        SettingsSection {
            heading: i18n("Uke keyboard")
            PreferenceSwitch { text: i18n("Translucent blurred background"); preference: "blurBackground" }
            PreferenceSwitch {
                objectName: "normalTabSwitch"
                text: i18n("Show Tab key in normal mode")
                preference: "showTab"
            }
            FormCard.FormButtonDelegate {
                text: i18n("Toggle floating keyboard")
                enabled: page.writable && page.preferences.ukeSelected
                onClicked: page.launch("float")
            }
            FormCard.FormButtonDelegate {
                text: i18n("Toggle PC keyboard and touchpad")
                enabled: page.writable && page.preferences.ukeSelected
                onClicked: page.launch("desktop")
            }
        }
        Controls.ComboBox {
            id: category
            objectName: "keyboard-options-category"
            Layout.fillWidth: true
            Accessible.name: i18n("Advanced keyboard settings")
            model: [i18n("Layout and sizes"), i18n("Appearance"), i18n("Static mode"), i18n("Touchpad"), i18n("PC keyboard")]
        }
        Loader {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            sourceComponent: [layoutOptions, appearanceOptions, staticOptions,
                              touchpadOptions, pcOptions][category.currentIndex] ?? null
        }
    }
    Component {
        id: layoutOptions
        SettingsSection {
            PreferenceSwitch { text: i18n("Show arrow keys"); preference: "showArrows" }
            PreferenceSwitch { text: i18n("Show Ctrl and Alt"); preference: "showModifiers" }
            PreferenceSwitch { text: i18n("Show number row"); preference: "showNumbers" }
            PreferenceSwitch { text: i18n("Add Home and End to the number row"); preference: "showHomeEnd"; enabled: page.writable && !!page.preferences.showNumbers }
            PreferenceSwitch { text: i18n("Show alternate characters in key corners"); preference: "showAlternativeHints" }
            PreferenceSwitch { text: i18n("Show Hunspell suggestions on the touch keyboard"); preference: "showWordSuggestions" }
            PreferenceSwitch { text: i18n("Replace language key with emoji"); preference: "emojiKey" }
            PreferenceSwitch { text: i18n("Split the keyboard in tablet mode"); preference: "tabletLayout" }
            PreferenceSwitch { text: i18n("Slide down to hide the docked keyboard"); preference: "slideToHide" }
            Percent { title: i18n("Docked keyboard height"); preference: "dockPercent"; low: 20; high: 50; increment: 1; fallback: 30 }
            Percent { title: i18n("Floating keyboard height"); preference: "floatPercent"; low: 30; high: 65; increment: 1; fallback: 40 }
        }
    }
    Component {
        id: appearanceOptions
        SettingsSection {
            PreferenceSwitch { text: i18n("Preview keys as you type"); preference: "keyPreview" }
            Percent { title: i18n("Background opacity with blur"); preference: "backgroundOpacity"; low: 10; high: 100; increment: 10; fallback: 70; enabled: page.writable && !!page.preferences.blurBackground }
            Percent { title: i18n("Key opacity with blur"); preference: "keyOpacity"; low: 10; high: 100; increment: 10; fallback: 20; enabled: page.writable && !!page.preferences.blurBackground }
        }
    }
    Component {
        id: staticOptions
        SettingsSection {
            PreferenceSwitch { text: i18n("Use the touch layout in static mode"); preference: "staticTouch" }
            Percent { title: i18n("Keyboard share"); preference: "staticPercent"; low: 40; high: 70; increment: 1; fallback: 55 }
            PreferenceSwitch { text: i18n("Touchpad above keyboard"); preference: "padAbove" }
            PreferenceSwitch { text: i18n("Side buttons below 90% width"); preference: "sideControls"; enabled: page.writable && (page.preferences.touchpadWidth ?? 56) < 90 }
        }
    }
    Component {
        id: touchpadOptions
        SettingsSection {
            Percent { title: i18n("Touchpad width"); preference: "touchpadWidth"; low: 40; high: 100; increment: 1; fallback: 56 }
            Percent { title: i18n("Pointer speed"); preference: "pointerSpeed"; low: 40; high: 300; increment: 10; fallback: 100 }
            PreferenceSwitch { text: i18n("Ignore touches while typing"); preference: "typingGuard" }
            PreferenceSwitch { text: i18n("Natural scrolling"); preference: "naturalScrolling" }
            PreferenceSwitch { text: i18n("Drag lock"); preference: "dragLock"; description: i18n("Allow up to 2.5 seconds to lift and reposition your finger. Tap to release.") }
            PreferenceSwitch { text: i18n("Continue dragging at edges"); preference: "edgeMotion" }
            PreferenceSwitch { text: i18n("Left click button"); preference: "leftButton" }
            PreferenceSwitch { text: i18n("Middle click button"); preference: "middleButton" }
            PreferenceSwitch { text: i18n("Right click button"); preference: "rightButton" }
        }
    }
    Component {
        id: pcOptions
        SettingsSection {
            PreferenceSwitch { text: i18n("Use the ANSI layout instead of ISO"); preference: "ansi" }
            PreferenceSwitch { text: i18n("Show numeric keypad"); preference: "numberPad" }
            PreferenceSwitch { text: i18n("Function keys"); preference: "functionRow" }
            PreferenceSwitch { text: i18n("Navigation keys"); preference: "navigation" }
            PreferenceSwitch { text: i18n("Modifier row"); preference: "modifiers" }
        }
    }
}
