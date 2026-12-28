// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Dialogs as Dialogs
import QtQuick.Controls as QQC
import org.kde.kirigami as Kirigami
import org.kde.ki18n
import org.kde.plasma.components as PC

PC.ScrollView {
    id: view
    required property var control
    // Retain the newest intent per setting while one helper verifies its write.
    property var queue: []
    property var running: null
    property string lastError: ""
    readonly property bool pending: running !== null || queue.length > 0 || !!control.usbSession?.busy
    readonly property bool busy: control.applying || control.displayBusy || control.sessionBusy
    readonly property bool choosingFile: filePicker.active
    function shown(key, actual) {
        const next = queue.find(item => item.key === key)
        return next ? next.value : running?.key === key ? running.value : actual
    }
    function request(key, value, run) {
        if (!pending) lastError = ""
        queue = queue.filter(item => item.key !== key).concat([{key, value, run}])
        pump()
    }
    function pump() {
        if (busy) return
        if (running) {
            if (control.failed) lastError = control.usbBlocked
                ? tr.i18n("Disconnect USB accessories and stop USB serial sessions first.")
                : running.key === "static" ? tr.i18n("Check the external display and keyboard mode.")
                : tr.i18n("Could not confirm the change.")
            running = null
        }
        if (!queue.length) return
        running = queue[0]
        queue = queue.slice(1)
        running.run(running.value)
        if (!busy) pump()
    }
    // Starting the next write here would re-enter the busy binding.
    onBusyChanged: if (!busy && pending) {
        if (queue.length) Qt.callLater(pump)
        else pump()
    }
    readonly property bool hasPolicy: control.panel.tablet_rotation_supported === true
    readonly property string policy: shown("rotation", control.panel.rotation_policy ?? "")
    readonly property bool tabletOnly: hasPolicy && policy === "inTabletMode"
    readonly property bool automatic: hasPolicy ? tabletOnly || policy === "always" : shown("rotation", control.panel.rotation === true ? "always" : "never") !== "never"
    property bool rememberTablet: false
    readonly property int gap: Kirigami.Units.largeSpacing
    readonly property int targetSize: Kirigami.Units.gridUnit * 2
    contentWidth: availableWidth
    QQC.ScrollBar.horizontal.policy: QQC.ScrollBar.AlwaysOff

    KLocalizedQmlContext {
        id: tr
        translationDomain: "plasma_applet_org.senemos.uke.controls"
    }
    component Symbol: Kirigami.Icon {
        implicitWidth: Kirigami.Units.iconSizes.smallMedium
        implicitHeight: implicitWidth
        Accessible.ignored: true
    }
    component Toggle: PC.SwitchDelegate {
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        Layout.minimumHeight: view.targetSize
    }
    ColumnLayout {
        width: view.availableWidth
        spacing: Kirigami.Units.smallSpacing
        Kirigami.InlineMessage {
            objectName: "error"
            Layout.fillWidth: true
            visible: view.control.failed || view.lastError !== ""
            type: Kirigami.MessageType.Error
            text: view.lastError || (view.control.usbBlocked
                ? tr.i18n("Disconnect USB accessories and stop USB serial sessions first.")
                : tr.i18n("Could not confirm the change."))
        }
        ColumnLayout {
            Layout.fillWidth: true
            Layout.leftMargin: view.gap
            Layout.rightMargin: view.gap
            spacing: 0
            RowLayout {
                Layout.fillWidth: true
                Layout.minimumHeight: view.targetSize
                Symbol { source: "battery" }
                PC.Label {
                    Layout.fillWidth: true
                    text: tr.i18n("Charge limits")
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
                PC.ToolButton {
                    objectName: "apply"
                    visible: range.dirty
                    enabled: range.enabled && !range.first.pressed && !range.second.pressed
                    icon.name: "dialog-ok-apply"
                    text: tr.i18n("Apply charge limits")
                    display: QQC.AbstractButton.IconOnly
                    Accessible.name: text
                    QQC.ToolTip.text: text
                    QQC.ToolTip.visible: hovered
                    onClicked: view.request("charge", [range.first.value, range.second.value], v => view.control.setCharge(v[0], v[1]))
                }
            }
            PC.Label {
                objectName: "chargeMode"
                Layout.fillWidth: true
                wrapMode: Text.WordWrap
                text: {
                    switch (view.control.chargeMode) {
                    case "turbo": return tr.i18n("Turbo charging")
                    case "fast": return tr.i18n("Fast charging")
                    case "standard": return tr.i18n("Standard charging")
                    case "trickle": return tr.i18n("Trickle charging")
                    case "charging": return tr.i18n("Charging speed unknown")
                    case "full": return tr.i18n("Fully charged")
                    case "discharging": return tr.i18n("On battery")
                    case "not-charging": return tr.i18n("Not charging")
                    default: return tr.i18n("Charging mode unavailable")
                    }
                }
            }
            RowLayout {
                Layout.fillWidth: true
                PC.Label {
                    id: startLabel
                    text: tr.i18n("Start at %1", range.known ? tr.i18n("%1%", range.first.value) : "—")
                }
                Item { Layout.fillWidth: true }
                PC.Label {
                    id: stopLabel
                    text: tr.i18n("Stop at %1", range.known ? tr.i18n("%1%", range.second.value) : "—")
                }
            }
            PC.RangeSlider {
                id: range
                objectName: "limits"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.minimumHeight: view.targetSize
                readonly property var saved: view.control.charge
                readonly property bool known: saved.stop > 0 || (saved.unset === true && saved.admitted === true)
                readonly property bool dirty: known && (first.value !== saved.start || second.value !== saved.stop)
                enabled: known && saved.admitted === true
                Accessible.name: tr.i18n("Charge limits")
                Accessible.description: startLabel.text + ", " + stopLabel.text
                from: 50
                to: 100
                stepSize: 1
                snapMode: QQC.RangeSlider.SnapAlways
                function restore() {
                    setValues(saved.start || 70, saved.stop || 80)
                    first.handle.Accessible.name = startLabel.text
                    second.handle.Accessible.name = stopLabel.text
                }
                Component.onCompleted: restore()
                onSavedChanged: if (first.handle && second.handle) restore()
                first.onMoved: {
                    first.value = Math.min(95, second.value - 1, Math.round(first.value))
                    first.handle.Accessible.name = startLabel.text
                }
                second.onMoved: {
                    second.value = Math.max(55, first.value + 1, Math.round(second.value))
                    second.handle.Accessible.name = stopLabel.text
                }
            }
        }
        Toggle {
            id: night
            objectName: "night"
            text: tr.i18n("Night charging")
            icon.name: "weather-clear-night"
            enabled: typeof view.control.sessionState.night === "boolean"
            checked: view.shown("night", view.control.sessionState.night === true)
            onToggled: view.request("night", checked, v => view.control.setNight(v))
        }
        ColumnLayout {
            id: schedule
            Layout.fillWidth: true
            Layout.leftMargin: view.gap
            Layout.rightMargin: view.gap
            visible: night.checked && !!view.control.sessionState.wake
            readonly property string wake: view.shown("target", view.control.sessionState.wake || "learn")
            readonly property bool fixed: wake.includes(":")
            readonly property bool readingAlarm: view.control.sessionBusy || view.control.sessionState.alarmStatus === "reading"
                || (wake === "alarm" && view.control.sessionState.wake !== wake)
            readonly property string timeText: fixed ? wake : wake === "alarm" && !readingAlarm ? (view.control.sessionState.alarm || "") : ""
            function choose(target) {
                view.request("target", target, v => view.control.setNightTarget(v === "alarm" ? 1440 :
                    v === "learn" ? 1441 : Number(v.slice(0, 2)) * 60 + Number(v.slice(3))))
            }
            PC.Label {
                Layout.fillWidth: true
                text: schedule.timeText ? tr.i18n("Finish charging by") : tr.i18n("Set a manual finish time")
                font.weight: Font.DemiBold
            }
            RowLayout {
                Layout.fillWidth: true
                PC.SpinBox {
                    id: hours
                    objectName: "hours"
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    from: 0
                    to: 23
                    wrap: true
                    value: schedule.timeText ? Number(schedule.timeText.slice(0, 2)) : 7
                    textFromValue: value => String(value).padStart(2, "0")
                    Accessible.name: tr.i18n("Hour")
                }
                PC.Label { text: ":" }
                PC.SpinBox {
                    id: minutes
                    objectName: "minutes"
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    from: 0
                    to: 59
                    wrap: true
                    value: schedule.timeText ? Number(schedule.timeText.slice(3)) : 0
                    textFromValue: value => String(value).padStart(2, "0")
                    Accessible.name: tr.i18n("Minute")
                }
                PC.ToolButton {
                    objectName: "applyTime"
                    icon.name: "dialog-ok-apply"
                    Accessible.name: tr.i18n("Use this time")
                    QQC.ToolTip.text: Accessible.name
                    QQC.ToolTip.visible: hovered
                    onClicked: schedule.choose(hours.displayText + ":" + minutes.displayText)
                }
            }
            RowLayout {
                Layout.fillWidth: true
                PC.Button {
                    objectName: "alarm"
                    Layout.fillWidth: true
                    text: tr.i18n("Use alarm")
                    icon.name: "appointment-new"
                    checked: schedule.wake === "alarm"
                    onClicked: schedule.choose("alarm")
                }
                PC.Button {
                    objectName: "learn"
                    Layout.fillWidth: true
                    text: tr.i18n("Learn")
                    checked: schedule.wake === "learn"
                    onClicked: schedule.choose("learn")
                }
            }
            PC.Label {
                objectName: "targetStatus"
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: schedule.fixed ? tr.i18n("Target time %1", schedule.wake)
                    : schedule.wake === "learn" ? tr.i18n("Uses your charging history.")
                    : schedule.readingAlarm ? tr.i18nd("uke-control-qt", "Reading…")
                    : view.control.sessionState.alarmStatus === "failed" ? tr.i18n("Unavailable")
                    : view.control.sessionState.alarm ? tr.i18n("Next alarm %1", view.control.sessionState.alarm)
                    : tr.i18n("No alarm in the next 12 hours. Using charging history.")
            }
        }
        Kirigami.Separator { Layout.fillWidth: true }
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: view.gap
            Layout.rightMargin: view.gap
            Layout.topMargin: Kirigami.Units.smallSpacing
            Symbol { source: light.value > 0 ? "flashlight-on" : "flashlight-off" }
            PC.Label { text: tr.i18n("Flashlight"); font.weight: Font.DemiBold }
            Item { Layout.fillWidth: true }
            PC.Label {
                id: lightReading
                objectName: "torchReading"
                Layout.minimumWidth: 0
                wrapMode: Text.Wrap
                text: !light.enabled ? (view.control.torchBusy ? tr.i18nd("uke-control-qt", "Reading…") : tr.i18n("Unavailable"))
                    : light.value === 0 && view.control.torch.on === true && !light.reported ? tr.i18nd("uke-control-qt", "Not reported")
                    : light.value === 0 ? tr.i18n("Off")
                    : tr.i18n("%1 / %2 · %3%", Math.round(light.value / light.stepSize), 100 / light.stepSize, Math.round(light.value))
            }
        }
        PC.Slider {
            id: light
            objectName: "torch"
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.minimumHeight: view.targetSize
            Layout.leftMargin: view.gap
            Layout.rightMargin: view.gap
            Accessible.name: tr.i18n("Flashlight")
            Accessible.description: lightReading.text
            readonly property int reported: view.control.torch.on ? view.control.torch.level : 0
            enabled: view.control.torch.available === true && (view.control.torch.step === 50 || view.control.torch.step === 5)
            from: 0
            to: 100
            stepSize: view.control.torch.step || 50
            snapMode: QQC.Slider.SnapAlways
            value: view.shown("torch", reported)
            function commit() {
                if (!pressed && enabled && value !== view.shown("torch", reported)) view.request("torch", value, v => view.control.flashlight(v))
            }
            onMoved: if (!pressed) commit()
            onPressedChanged: if (!pressed) Qt.callLater(commit)
        }
        Kirigami.Separator { Layout.fillWidth: true }
        Toggle {
            id: rotationSwitch
            objectName: "rotation"
            text: tr.i18n("Automatic rotation")
            icon.name: "object-rotate-right"
            enabled: typeof view.control.panel.rotation === "boolean"
                && (!view.hasPolicy || ["always", "inTabletMode", "never"].includes(view.policy))
            checked: view.automatic
            onToggled: {
                if (!checked) view.rememberTablet = view.tabletOnly
                view.request("rotation", !checked ? "never" : view.hasPolicy && view.rememberTablet ? "inTabletMode" : "always",
                    v => view.control.preference("desktop.rotation", v === "never" ? "off" : v === "inTabletMode" ? "tablet" : "on"))
            }
            contentItem: RowLayout {
                spacing: rotationSwitch.spacing
                Kirigami.Icon {
                    source: rotationSwitch.icon.name
                    implicitWidth: rotationSwitch.icon.width
                    implicitHeight: rotationSwitch.icon.height
                    Accessible.ignored: true
                }
                PC.Label {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    text: rotationSwitch.text
                    wrapMode: Text.WordWrap
                    Accessible.ignored: true
                }
                PC.CheckBox {
                    objectName: "tablet"
                    Layout.minimumHeight: view.targetSize
                    icon.name: "tablet"
                    display: QQC.AbstractButton.IconOnly
                    Accessible.name: tr.i18n("Only in tablet mode")
                    QQC.ToolTip.text: Accessible.name
                    QQC.ToolTip.visible: hovered || down
                    visible: view.hasPolicy
                    enabled: rotationSwitch.enabled && view.automatic
                    checked: view.tabletOnly || (!view.automatic && view.rememberTablet)
                    onToggled: view.request("rotation", checked ? "inTabletMode" : "always", v => view.control.preference("desktop.rotation", v === "inTabletMode" ? "tablet" : "on"))
                }
                Item { Layout.preferredWidth: rotationSwitch.indicator.width }
            }
        }
        Toggle {
            id: automaticSwitch
            objectName: "automatic"
            text: tr.i18n("Automatic brightness")
            icon.name: "brightness-high"
            enabled: typeof view.control.panel.automatic_brightness === "boolean"
            checked: view.shown("brightness", view.control.panel.automatic_brightness === true)
            onToggled: view.request("brightness", checked, v => view.control.preference("desktop.brightness", v ? "on" : "off"))
        }
        ColumnLayout {
            Layout.fillWidth: true
            Layout.leftMargin: view.gap
            Layout.rightMargin: view.gap
            spacing: 0
            visible: automaticSwitch.checked
            PC.Slider {
                id: profile
                objectName: "brightnessProfile"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.minimumHeight: view.targetSize
                readonly property var profileNames: ["dim", "normal", "bright"]
                readonly property var labels: [tr.i18n("Dim"), tr.i18n("Normal"), tr.i18n("Bright")]
                readonly property string selected: view.shown("profile", view.control.panel.brightnessProfile ?? "")
                Accessible.name: tr.i18n("Automatic brightness profile")
                Accessible.description: enabled ? labels[value] : profileHint.text
                enabled: view.control.panel.profileAvailable === true
                from: 0
                to: 2
                stepSize: 1
                snapMode: QQC.Slider.SnapAlways
                value: selected === "dim" ? 0 : selected === "bright" ? 2 : 1
                function commit() {
                    if (visible && enabled && !pressed && profile.profileNames[value] !== selected)
                        view.request("profile", profile.profileNames[value], v => view.control.setBrightnessProfile(v))
                }
                onMoved: if (!pressed) commit()
                onPressedChanged: if (!pressed) Qt.callLater(commit)
            }
            RowLayout {
                Layout.fillWidth: true
                Repeater {
                    model: profile.labels
                    delegate: PC.Label {
                        required property int index
                        required property string modelData
                        Layout.fillWidth: true
                        Layout.preferredWidth: 0
                        horizontalAlignment: index === 0 ? Text.AlignLeft : index === 1 ? Text.AlignHCenter : Text.AlignRight
                        text: modelData
                        font.weight: profile.value === index && (profile.pressed || profile.selected !== "") ? Font.DemiBold : Font.Normal
                        wrapMode: Text.Wrap
                    }
                }
            }
            PC.Label {
                id: profileHint
                objectName: "profileHint"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.topMargin: Kirigami.Units.smallSpacing
                font: Kirigami.Theme.smallFont
                wrapMode: Text.Wrap
                visible: !view.busy && !profile.enabled
                text: view.control.panel.profilePending
                    ? tr.i18n("Another brightness change is pending.")
                    : tr.i18n("Brightness profiles are unavailable.")
            }
        }
        Toggle {
            objectName: "tone"
            text: tr.i18n("True Tone")
            icon.name: "preferences-desktop-color"
            QQC.ToolTip.text: tr.i18n("Adjust white balance to ambient light")
            QQC.ToolTip.visible: hovered
            enabled: typeof view.control.panel.trueTone === "boolean"
            checked: view.shown("tone", view.control.panel.trueTone === true)
            onToggled: view.request("tone", checked, v => view.control.setTrueTone(v))
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: view.gap
            Layout.rightMargin: view.gap
            visible: typeof view.control.panel.strength === "number"
            enabled: view.shown("tone", view.control.panel.trueTone === true)
            PC.Slider {
                id: strength
                objectName: "strength"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.minimumHeight: view.targetSize
                Accessible.name: tr.i18n("True Tone strength")
                from: 0
                to: 6
                stepSize: 1
                snapMode: QQC.Slider.SnapAlways
                value: view.shown("strength", Math.round((view.control.panel.strength ?? 0) * 6 / 100))
                function commit() {
                    if (enabled && !pressed && value !== view.shown("strength", Math.round(view.control.panel.strength * 6 / 100)))
                        view.request("strength", value, v => view.control.setStrength(v))
                }
                onMoved: if (!pressed) commit()
                onPressedChanged: if (!pressed) Qt.callLater(commit)
            }
            PC.Label {
                text: tr.i18n("%1%", Math.round(strength.value * 100 / 6))
                horizontalAlignment: Text.AlignRight
                Layout.minimumWidth: Kirigami.Units.gridUnit * 3
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: view.gap
            Layout.rightMargin: view.gap
            visible: typeof view.control.panel.warmth === "number" && view.control.panel.warmthLimit > 0
            PC.Label { text: tr.i18n("Cool") }
            PC.Slider {
                id: warmth
                objectName: "warmth"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.minimumHeight: view.targetSize
                Accessible.name: tr.i18n("Manual warmth")
                from: -to
                to: view.control.panel.warmthLimit || 100
                stepSize: to / 2
                snapMode: QQC.Slider.SnapAlways
                readonly property int reported: view.shown("warmth", view.control.panel.warmth ?? 0)
                value: Math.round(reported / stepSize) * stepSize
                readonly property int amount: Math.sign(value) * Math.round(Math.abs(value))
                QQC.ToolTip.visible: pressed
                QQC.ToolTip.text: tr.i18n("%1%", amount)
                function commit() {
                    if (visible && !pressed && amount !== reported)
                        view.request("warmth", amount, v => view.control.setWarmth(v))
                }
                onMoved: if (!pressed) commit()
                onPressedChanged: if (!pressed) Qt.callLater(commit)
            }
            PC.Label { text: tr.i18n("Warm") }
            PC.ToolButton {
                objectName: "resetWarmth"
                icon.name: "edit-undo-symbolic"
                text: tr.i18n("Reset warmth")
                display: QQC.AbstractButton.IconOnly
                enabled: warmth.reported !== 0
                QQC.ToolTip.visible: hovered
                QQC.ToolTip.text: text
                onClicked: view.request("warmth", 0, v => view.control.setWarmth(v))
            }
        }
        Toggle {
            objectName: "wet"
            text: tr.i18n("Wet touch filter")
            icon.name: "input-touchscreen"
            enabled: typeof view.control.options.wet === "boolean"
            checked: view.shown("wet", view.control.options.wet === true)
            onToggled: view.request("wet", checked, v => view.control.setWet(v))
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: view.gap
            Layout.rightMargin: view.gap
            Layout.minimumHeight: view.targetSize
            Symbol { source: "view-refresh" }
            PC.Label {
                Layout.fillWidth: true
                text: tr.i18n("VRR")
            }
            PC.ComboBox {
                id: vrr
                objectName: "vrrPolicy"
                // Plasma’s editable text measures itself against the allocated width.
                FontMetrics { id: vrrFont; font: vrr.font }
                implicitHeight: Math.max(view.targetSize, Math.ceil(vrrFont.height) + topPadding + bottomPadding)
                implicitWidth: Math.max(Kirigami.Units.gridUnit * 8,
                    Math.ceil(Math.max(...model.map(option => vrrFont.advanceWidth(option.label)),
                        vrrFont.advanceWidth(tr.i18n("Unavailable")))) + leftPadding + rightPadding)
                Layout.minimumWidth: 0
                Layout.minimumHeight: view.targetSize
                Accessible.name: tr.i18n("Variable refresh rate")
                QQC.ToolTip.text: Accessible.name
                QQC.ToolTip.visible: hovered && !down
                model: [
                    { policy: "never", label: tr.i18n("Off") },
                    { policy: "automatic", label: tr.i18n("Automatic") },
                    { policy: "always", label: tr.i18n("Always") }
                ]
                textRole: "label"
                valueRole: "policy"
                readonly property int reported: model.findIndex(option => option.policy === view.shown("vrr", view.control.panel.vrrPolicy))
                currentIndex: reported
                enabled: reported >= 0
                displayText: reported >= 0 ? currentText : view.control.displayBusy ? "…" : tr.i18n("Unavailable")
                onActivated: index => {
                    // Keep the selection tied to KScreen even if the request fails.
                    currentIndex = Qt.binding(() => vrr.reported)
                    if (enabled && index !== reported) view.request("vrr", valueAt(index), v => view.control.setVrrPolicy(v))
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: view.gap
            Layout.rightMargin: view.gap
            Layout.minimumHeight: view.targetSize
            Symbol { source: "video-display" }
            PC.Label {
                Layout.fillWidth: true
                text: tr.i18n("Minimum VRR")
                wrapMode: Text.WordWrap
            }
            PC.Label {
                objectName: "noVrr"
                visible: !floor.visible
                text: tr.i18n("Live change unavailable")
                opacity: 0.7
                wrapMode: Text.WordWrap
                Layout.maximumWidth: view.availableWidth * 0.46
            }
            PC.ComboBox {
                id: floor
                objectName: "floor"
                Accessible.name: tr.i18n("Minimum VRR in Hz")
                visible: view.control.options.floor >= 30
                FontMetrics { id: floorFont; font: floor.font }
                implicitHeight: Math.max(view.targetSize, Math.ceil(floorFont.height) + topPadding + bottomPadding)
                implicitWidth: vrr.implicitWidth
                Layout.minimumWidth: 0
                readonly property int ceiling: view.control.options.maximum ?? 30
                readonly property int selected: view.shown("floor", view.control.options.floor ?? 30)
                model: [...new Set([30, 48, 60, 72, 90, 96, 120, ceiling, selected])]
                    .filter(hz => hz >= 30 && hz <= ceiling).sort((a, b) => a - b)
                    .map(hz => ({ hz, label: tr.i18n("%1 Hz", hz) }))
                textRole: "label"
                valueRole: "hz"
                currentIndex: model.findIndex(item => item.hz === selected)
                onActivated: index => {
                    const hz = valueAt(index)
                    currentIndex = Qt.binding(() => floor.model.findIndex(item => item.hz === floor.selected))
                    if (hz !== selected) view.request("floor", hz, v => view.control.setFloor(v))
                }
            }
        }
        Kirigami.Separator { Layout.fillWidth: true }
        Toggle {
            objectName: "usb"
            text: tr.i18n("USB data")
            icon.name: "drive-removable-media-usb"
            QQC.ToolTip.text: tr.i18n("When off, USB only charges the tablet.")
            QQC.ToolTip.visible: hovered
            enabled: view.control.usb >= 0
            checked: view.shown("usb", view.control.usb === 1)
            onToggled: view.request("usb", checked, v => view.control.setUsb(v))
        }
        Toggle {
            objectName: "usbLock"
            text: tr.i18n("Block new USB devices when locked")
            icon.name: "object-locked"
            QQC.ToolTip.text: text
            QQC.ToolTip.visible: hovered
            enabled: view.control.usb === 1
            checked: view.shown("usbLock", view.control.locked)
            onToggled: view.request("usbLock", checked, v => view.control.setLocked(v))
        }
        RowLayout {
            Layout.fillWidth: true
            visible: !!usbMode.session
            PC.ComboBox {
                id: usbMode
                QQC.ToolTip.text: session?.error || displayText
                QQC.ToolTip.visible: hovered
                // Independent of the editable field and of the scrollbar width.
                implicitHeight: view.targetSize
                implicitWidth: Kirigami.Units.gridUnit * 13
                Layout.minimumWidth: 0
                objectName: "usbMode"
                Layout.fillWidth: true
                Layout.minimumHeight: view.targetSize
                readonly property var session: view.control.usbSession || null
                readonly property var info: session?.state || ({})
                readonly property bool available: !!session && !!info.mode
                visible: !!session
                enabled: available && !session.busy && !!info.attached && !!info.permitted && view.control.usb === 1
                Accessible.name: tr.i18n("USB connection")
                model: [
                    {key: "charge", name: tr.i18n("Stop sharing")},
                    {key: "mtp", name: tr.i18n("File transfer (MTP)")},
                    {key: "ptp", name: tr.i18n("Photos and videos (PTP)")},
                    {key: "adb", name: "ADB"}, {key: "mtp+adb", name: "MTP + ADB"},
                    {key: "serial", name: tr.i18n("USB serial")},
                    {key: "serial+adb", name: "ADB + Serial"},
                    {key: "mtp+serial", name: "MTP + Serial"},
                    {key: "mtp+serial+adb", name: "MTP + ADB + Serial"},
                    {key: "ethernet", name: "USB Ethernet"}, {key: "ethernet+adb", name: "Ethernet + ADB"},
                    {key: "ethernet+serial", name: "Ethernet + Serial"},
                    {key: "mtp+ethernet+adb", name: "Ethernet + MTP + ADB"},
                    {key: "tether", name: tr.i18n("Share internet")},
                    {key: "midi", name: "MIDI"}, {key: "audio", name: "USB Audio"},
                    {key: "midi+audio", name: "MIDI + Audio"},
                    {key: "webcam", name: tr.i18n("Webcam")}, {key: "audio+webcam", name: "Webcam + Audio"},
                    {key: "hid", name: "HID"}, {key: "hid+adb", name: "HID + ADB"},
                    {key: "disk", name: tr.i18n("Read-only ISO")}
                ]
                textRole: "name"
                currentIndex: model.findIndex(row => row.key === info.mode)
                displayText: currentText || info.mode || tr.i18n("USB connection")
                Component.onCompleted: session?.refresh()
                onActivated: index => {
                    session.request(["mode",model[index].key])
                    currentIndex = Qt.binding(() => usbMode.model.findIndex(row => row.key === usbMode.info.mode))
                }
            }
            PC.ToolButton {
                objectName: "usbRefresh"
                Layout.minimumWidth: view.targetSize
                Layout.minimumHeight: view.targetSize
                icon.name: usbMode.session?.error ? "dialog-warning" : "view-refresh"
                Accessible.name: tr.i18n("Refresh USB status")
                QQC.ToolTip.text: usbMode.session?.error || Accessible.name
                QQC.ToolTip.visible: hovered
                enabled: !!usbMode.session && !usbMode.session.busy
                onClicked: usbMode.session.refresh()
            }
        }
        Toggle {
            objectName: "usbContinue"
            visible: !!usbMode.session
            text: tr.i18n("Continue sharing when locked")
            icon.name: "object-unlocked"
            QQC.ToolTip.text: tr.i18n("Keep the current USB session active until you unplug. This also keeps ADB active if enabled.")
            QQC.ToolTip.visible: hovered
            enabled: usbMode.available && !usbMode.session.busy
            checked: usbMode.info.profile?.lock !== "pause"
            onToggled: {
                if (enabled) usbMode.session.request(["lock",checked ? "continue" : "pause"])
                checked = Qt.binding(() => usbMode.info.profile?.lock !== "pause")
            }
        }
        Toggle {
            objectName: "usbAutoStart"
            visible: !!usbMode.session
            text: tr.i18n("Start this profile after unlock")
            icon.name: "drive-removable-media-usb"
            readonly property string saved: usbMode.info.profile?.automatic || "charge"
            QQC.ToolTip.text: saved === "charge" ? text : saved
            QQC.ToolTip.visible: hovered
            enabled: usbMode.available && !usbMode.session.busy && (saved !== "charge" || usbMode.info.mode !== "charge")
            checked: saved !== "charge" && (saved === usbMode.info.mode || usbMode.info.mode === "charge")
            onToggled: {
                if (enabled) usbMode.session.request(["auto",checked ? usbMode.info.mode : "charge"])
                checked = Qt.binding(() => saved !== "charge" && (saved === usbMode.info.mode || usbMode.info.mode === "charge"))
            }
        }
        Toggle {
            objectName: "wiredAdb"
            // Connection feedback stays outside the layout. A key request
            // belongs to the desktop dialog, even when the tray is closed.
            visible: !!usbMode.session
            QQC.ToolTip.text: usbMode.info.adb_authenticated
                ? (usbMode.info.adb_isolated === true
                ? tr.i18n("ADB connected in an isolated shell.")
                : tr.i18n("ADB connected. The computer can run commands as you.")) : text
            QQC.ToolTip.visible: hovered
            text: tr.i18n("Wired ADB")
            icon.name: "utilities-terminal"
            enabled: usbMode.enabled && usbMode.info.mode !== "disk"
            checked: (usbMode.info.mode || "").split("+").includes("adb")
            onToggled: {
                if (enabled) usbMode.session.request(["adb",checked ? "on" : "off"])
                checked = Qt.binding(() => (usbMode.info.mode || "").split("+").includes("adb"))
            }
        }
        PC.Button {
            Layout.fillWidth: true
            visible: !!usbMode.info.restart
            text: tr.i18n("Review ADB restart request") + " (" + (usbMode.info.restart || "") + ")"
            enabled: usbMode.enabled
            onClicked: usbMode.session.request(["adb","restart",usbMode.info.restart])
        }
        Toggle {
            objectName: "serial"
            text: tr.i18n("USB serial (developer)")
            icon.name: "utilities-terminal"
            readonly property bool managed: usbMode.available && usbMode.info.mode !== "charge" && view.control.sessionState.owned !== true
            enabled: managed ? usbMode.enabled && usbMode.info.mode !== "disk"
                : (view.control.sessionState.owned === true || (view.control.usb === 1 && view.control.sessionState.ready === true))
            function selected() {
                return managed ? usbMode.info.mode.split("+").includes("serial") : view.shown("serial", view.control.sessionState.owned === true)
            }
            checked: selected()
            QQC.ToolTip.text: tr.i18n("Connect a computer in USB Device mode to start a serial session.")
            QQC.ToolTip.visible: hovered
            onToggled: {
                if (managed) usbMode.session.request(["serial", checked ? "on" : "off"])
                else view.request("serial", checked, v => view.control.setSerial(v))
                checked = Qt.binding(selected)
            }
        }
        Kirigami.Separator { Layout.fillWidth: true }
        PC.ItemDelegate {
            objectName: "miracast"
            Layout.fillWidth: true
            Layout.minimumHeight: view.targetSize
            icon.name: "network-wireless"
            text: view.control.cast.sharing ? tr.i18n("Disconnect Miracast")
                : view.control.cast.scanning ? tr.i18n("Stop searching") : tr.i18n("Find Miracast displays")
            onClicked: view.control.searchDisplays()
        }
        PC.Label {
            Layout.fillWidth: true
            Layout.leftMargin: view.gap
            Layout.rightMargin: view.gap
            text: view.control.cast.scanning ? tr.i18n("Searching for displays…") : view.control.cast.status
            visible: text.length > 0
            wrapMode: Text.WordWrap
            textFormat: Text.PlainText
        }
        GridLayout {
            id: modes
            columns: desktop.implicitWidth + media.implicitWidth + columnSpacing <= width ? 2 : 1
            Layout.fillWidth: true
            Layout.leftMargin: view.gap
            Layout.rightMargin: view.gap
            visible: !view.control.cast.sharing && view.control.cast.receivers.length > 0
            PC.RadioButton {
                id: desktop
                objectName: "desktop"
                Layout.fillWidth: true
                checked: true
                text: tr.i18n("Send desktop")
            }
            PC.RadioButton {
                id: media
                objectName: "media"
                Layout.fillWidth: true
                text: tr.i18n("Send media")
            }
        }
        PC.CheckBox {
            id: extend
            objectName: "extend"
            Layout.leftMargin: view.gap
            visible: modes.visible && desktop.checked
            text: tr.i18n("Extend desktop")
        }
        PC.CheckBox {
            id: windowMode
            objectName: "windowMode"
            Layout.leftMargin: view.gap
            visible: modes.visible && media.checked
            text: tr.i18n("Share a player window and system audio")
            contentItem: PC.Label {
                text: windowMode.text
                leftPadding: windowMode.indicator.width + windowMode.spacing
                wrapMode: Text.WordWrap
            }
            Layout.fillWidth: true
        }
        PC.Label {
            Layout.leftMargin: view.gap
            Layout.rightMargin: view.gap
            Layout.fillWidth: true
            wrapMode: Text.WordWrap
            visible: modes.visible && media.checked && !windowMode.checked
            text: tr.i18n("Choose a display, then a local audio or video file.")
        }
        Loader {
            id: filePicker
            active: false
            property string peer
            sourceComponent: Dialogs.FileDialog {
                title: tr.i18n("Send media")
                fileMode: Dialogs.FileDialog.OpenFile
                Component.onCompleted: open()
                onAccepted: {
                    view.control.connectDisplay(filePicker.peer, "file", selectedFile)
                    filePicker.active = false
                }
                onRejected: filePicker.active = false
            }
        }
        Repeater {
            model: view.control.cast.sharing ? [] : view.control.cast.receivers
            delegate: PC.ItemDelegate {
                required property var modelData
                id: receiver
                objectName: "receiver"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.minimumHeight: view.targetSize
                Accessible.name: modelData.name
                contentItem: PC.Label {
                    text: receiver.modelData.name
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                }
                onClicked: {
                    if (media.checked && !windowMode.checked) {
                        filePicker.peer = modelData.path
                        filePicker.active = true
                    } else view.control.connectDisplay(modelData.path,
                        media.checked ? "window" : extend.checked ? "extend" : "mirror", "")
                }
            }
        }
        PC.ItemDelegate {
            objectName: "staticKeyboard"
            Layout.fillWidth: true
            Layout.minimumHeight: view.targetSize
            visible: view.control.panel.external === true
            enabled: view.control.sessionState.restartSession !== true
            icon.name: "input-keyboard"
            text: tr.i18n("Use tablet screen as keyboard")
            onClicked: view.request("static", true, () => view.control.requestKeyboard())
        }
        PC.Label {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.leftMargin: view.gap
            Layout.rightMargin: view.gap
            visible: view.control.panel.external === true && view.control.sessionState.restartSession === true
            wrapMode: Text.Wrap
            text: tr.i18n("Save your work and sign out of Plasma. Sign back in to use the updated keyboard and touchpad.")
        }
        Toggle {
            objectName: "sleep"
            text: tr.i18n("Disable fast cores during sleep")
            icon.name: "cpu"
            QQC.ToolTip.text: text
            QQC.ToolTip.visible: hovered
            enabled: typeof view.control.options.sleep === "boolean"
            checked: view.shown("sleep", view.control.options.sleep === true)
            onToggled: view.request("sleep", checked, v => view.control.setSleep(v))
        }
        Kirigami.Separator {
            Layout.fillWidth: true
            visible: keyboard.visible || pen.visible
        }
        RowLayout {
            id: keyboard
            objectName: "keyboard"
            visible: view.control.keyboard
            Layout.margins: Kirigami.Units.smallSpacing
            Symbol { source: "input-keyboard" }
            PC.Label { text: tr.i18n("Pogo keyboard connected") }
        }
        RowLayout {
            id: pen
            objectName: "pen"
            visible: view.control.pen >= -1
            Layout.margins: Kirigami.Units.smallSpacing
            Symbol { source: "draw-freehand" }
            PC.Label { text: tr.i18n("Focus Pen connected") }
            Item { Layout.fillWidth: true }
            PC.Label {
                objectName: "penLevel"
                visible: view.control.pen >= 0 && view.control.pen <= 100
                text: tr.i18n("%1%", view.control.pen)
            }
        }
    }
}
