// SPDX-License-Identifier: MIT
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

ColumnLayout {
    id: panel
    required property var controller
    property var draft: ({})
    property string target: ""
    property int sample: 1
    readonly property bool technical: draft.profile === "technical"
    readonly property bool keypadDemo: sample === 4
    readonly property bool timedDemo: sample === 5
    readonly property bool thermalDemo: sample === 6
    // The keypad has no editable field and passes no key identity to this counter.
    property int taps: 0
    property int keyPage: 0
    function resetDemo() {
        taps = 0
        keyPage = 0
    }
    function countTap() { taps = Math.min(taps + 1, 12) }
    onVisibleChanged: if (!visible) resetDemo()
    onSampleChanged: {
        resetDemo()
        if (draft.motion === "1" && draft.fade === "1") transition.restart()
    }
    readonly property bool dirty: Object.keys(draft).some(key => draft[key] !== controller.preferences[key])
    spacing: Kirigami.Units.largeSpacing
    function choose(key, value) {
        const next = Object.assign({}, draft)
        next[key] = value
        draft = next
    }
    function ask(mode) {
        target = mode
        confirmation.open()
    }
    Component.onCompleted: {
        draft = controller.preferences
        controller.refresh()
    }
    Connections {
        target: panel.controller
        function onLoaded() { panel.draft = panel.controller.preferences }
    }
    component Note: Controls.Label {
        Layout.fillWidth: true
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
    }
    Kirigami.Heading {
        level: 3
        text: i18nd("uke-control-qt", "Last system update")
    }
    Note {
        text: panel.controller.result || (panel.controller.busy ? i18nd("uke-control-qt", "Reading…")
                : i18nd("uke-control-qt", "Result not verified."))
    }
    FormCard.FormCard {
        FormCard.FormComboBoxDelegate {
            text: i18nd("uke-control-qt", "Preview")
            model: [i18nd("uke-control-qt", "Startup"), i18nd("uke-control-qt", "Installing updates"),
                    i18nd("uke-control-qt", "Waiting for result"), i18nd("uke-control-qt", "Update failed"),
                    i18nd("uke-control-qt", "Touch keyboard demo"), i18nd("uke-control-qt", "Update time demo"),
                    i18nd("uke-control-qt", "Thermal shutdown demo")]
            currentIndex: panel.sample
            onActivated: index => panel.sample = index
        }
        FormCard.FormComboBoxDelegate {
            id: device
            visible: panel.draft.logo === "auto"
            text: i18nd("uke-control-qt", "Example device")
            model: ["POCO Pad X1", "Xiaomi Pad 7", i18nd("uke-control-qt", "Other")]
            currentIndex: 0
        }
    }
    Rectangle {
        id: preview
        Layout.fillWidth: true
        implicitHeight: sampleColumn.implicitHeight + 48
        radius: Kirigami.Units.cornerRadius
        color: "black"
        readonly property color accent: panel.draft.contrast === "1" ? "white" : (panel.sample === 3 || panel.thermalDemo) ? "#ff525f" :
            panel.sample === 2 ? "#ffbf66" : ({"blue":"#76bbff", "teal":"#45dfce", "violet":"#ba9bff"})[panel.draft.accent] || "#76bbff"
        component Line: Controls.Label {
            Layout.fillWidth: true
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            color: "white"
            font.pixelSize: panel.draft.large === "1" ? 21 : 16
            visible: text.length > 0
        }
        ColumnLayout {
            id: sampleColumn
            width: parent.width - 32
            anchors.centerIn: parent
            spacing: 10
            opacity: 1
            NumberAnimation {
                id: transition
                target: sampleColumn
                property: "opacity"
                from: 0.35
                to: 1
                duration: 200
                easing.type: Easing.InOutQuad
            }
            Line {
                text: panel.sample >= 4 ? i18nd("uke-control-qt", "Simulation") : ""
                font.bold: true
                color: panel.draft.contrast === "1" ? "white" : "#ffcf82"
            }
            Image {
                id: wordmark
                objectName: "pocoWordmark"
                Layout.alignment: Qt.AlignHCenter
                Layout.preferredWidth: 120
                Layout.preferredHeight: 36
                visible: panel.draft.logo === "auto" && device.currentIndex === 0
                source: "poco-logo.svg"
                fillMode: Image.PreserveAspectFit
                Accessible.name: "POCO"
            }
            Line {
                text: wordmark.visible ? "" : panel.draft.logo === "fedora" || device.currentIndex === 2 ? "Fedora" : device.model[device.currentIndex]
                font.bold: true
            }
            Line {
                objectName: "sampleTitle"
                text: [
                    panel.draft.profile === "simple" || panel.draft.stages === "0" ? "" : i18nd("uke-control-qt", "Starting Fedora"),
                    i18nd("uke-control-qt", "Installing updates") + (panel.draft.percent === "1" ? i18nd("uke-control-qt", " 64%") : ""),
                    i18nd("uke-control-qt", "Waiting for result"),
                    i18nd("uke-control-qt", "Update failed"),
                    i18nd("uke-control-qt", "Tap any keys to try the layout. Never enter a real password."),
                    i18nd("uke-control-qt", "Installing updates") + (panel.draft.percent === "1" ? i18nd("uke-control-qt", " 64%") : ""),
                    i18nd("uke-control-qt", "Shutting down to prevent overheating")
                ][panel.sample]
            }
            Line {
                objectName: "demoDetail"
                text: panel.timedDemo ? i18nd("uke-control-qt", "About 2 minutes remaining") :
                      panel.thermalDemo ? i18nd("uke-control-qt", "Let the device cool down before restarting.") :
                      panel.keypadDemo ? i18nd("uke-control-qt", "The demo only counts taps. It cannot unlock the disk.") : ""
            }
            Line {
                objectName: "demoMask"
                text: panel.keypadDemo ? "●".repeat(panel.taps) || "―" : ""
                color: preview.accent
            }
            Flickable {
                id: pad
                objectName: "demoKeys"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                implicitHeight: 5 * cell + (interactive ? 18 : 0)
                visible: panel.keypadDemo
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                flickableDirection: Flickable.HorizontalFlick
                interactive: contentWidth > width
                contentWidth: Math.max(width, 12 * cell)
                contentHeight: height
                onVisibleChanged: contentX = 0
                Controls.ScrollBar.horizontal: Controls.ScrollBar {
                    policy: pad.interactive ? Controls.ScrollBar.AlwaysOn : Controls.ScrollBar.AlwaysOff
                }
                // Match the four rows and action key spans in Plymouth's pad.rs.
                readonly property var pages: [
                    ["1234567890", "qwertyuiopğü", "asdfghjklşi", "zxcvbnmöçı"],
                    ["1234567890", "QWERTYUIOPĞÜ", "ASDFGHJKLŞİ", "ZXCVBNMÖÇI"],
                    ["!@#$%^&*()", "-_=+[]{}<>", ";:'\"\\|~`", ",./?€£₺:"]
                ]
                readonly property int cell: Math.max(54, Math.min(74, Math.floor(width / 13)))
                readonly property int gap: 2 * Math.floor(cell / 16)
                component Key: Controls.Button {
                    property int units: 1
                    width: units * pad.cell - pad.gap
                    height: pad.cell - pad.gap
                    focusPolicy: Qt.TabFocus
                    padding: 0
                    contentItem: Text {
                        text: parent.text
                        textFormat: Text.PlainText
                        font.pixelSize: panel.draft.large === "1" ? 21 : 16
                        color: parent.highlighted || parent.down ? "#10141e" : "white"
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                    }
                    background: Rectangle {
                        radius: Kirigami.Units.cornerRadius
                        color: parent.highlighted || parent.down ? preview.accent :
                                parent.hovered ? "#394d67" : "#253348"
                        border.color: "white"
                        border.width: parent.visualFocus ? 2 : panel.draft.contrast === "1" ? 1 : 0
                    }
                }
                Column {
                    y: pad.gap / 2
                    width: pad.contentWidth
                    spacing: pad.gap
                    Repeater {
                        model: pad.visible ? pad.pages[panel.keyPage] : []
                        Row {
                            required property string modelData
                            anchors.horizontalCenter: parent.horizontalCenter
                            spacing: pad.gap
                            Repeater {
                                model: parent.modelData.split("")
                                Key {
                                    required property string modelData
                                    text: modelData
                                    onClicked: panel.countTap()
                                }
                            }
                        }
                    }
                    Row {
                        anchors.horizontalCenter: parent.horizontalCenter
                        spacing: pad.gap
                        Key {
                            objectName: "demoExit"
                            text: "×"
                            Accessible.name: i18nd("uke-control-qt", "Clear all taps")
                            onClicked: panel.resetDemo()
                        }
                        Key {
                            objectName: "demoCase"
                            units: 2
                            text: panel.keyPage === 1 ? "abc" : "ABC"
                            onClicked: panel.keyPage = panel.keyPage === 1 ? 0 : 1
                        }
                        Key {
                            objectName: "demoSymbols"
                            units: 2
                            text: panel.keyPage === 2 ? "abc" : "#+="
                            onClicked: panel.keyPage = panel.keyPage === 2 ? 0 : 2
                        }
                        Key {
                            objectName: "demoTap"
                            units: 3
                            text: "___"
                            Accessible.name: i18nd("uke-control-qt", "Space key")
                            onClicked: panel.countTap()
                        }
                        Key {
                            objectName: "demoDelete"
                            units: 2
                            text: "<-"
                            Accessible.name: i18nd("uke-control-qt", "Remove one tap")
                            onClicked: panel.taps = Math.max(panel.taps - 1, 0)
                        }
                        Key {
                            objectName: "demoOK"
                            units: 2
                            text: "OK"
                            highlighted: true
                            Accessible.name: i18nd("uke-control-qt", "Finish and reset the demo")
                            onClicked: panel.resetDemo()
                        }
                    }
                }
            }
            Line {
                text: panel.draft.stages === "1" && panel.draft.profile !== "simple" && [1,2].includes(panel.sample)
                    ? i18nd("uke-control-qt", "Do not switch off your device") : ""
            }
            Item {
                id: meter
                objectName: "splashMeter"
                Layout.alignment: Qt.AlignHCenter
                implicitWidth: 224
                implicitHeight: panel.draft.large === "1" ? 9 : 6
                visible: !panel.keypadDemo
                readonly property bool dots: panel.draft.bar === "dots"
                readonly property bool waiting: panel.sample === 0
                readonly property bool sweep: visible && waiting && panel.draft.motion === "1"
                readonly property real fraction: panel.sample === 1 || panel.timedDemo ? 0.64 : 1
                property real phase: 0
                readonly property real span: waiting ? 0.18 + 0.8 * travel * (1 - travel) : fraction
                readonly property real travel: sweep ? phase : 0.5
                readonly property real start: waiting ? travel * (1 - span) : 0
                SequentialAnimation on phase {
                    running: meter.sweep
                    loops: Animation.Infinite
                    NumberAnimation { from: 0; to: 1; duration: 1000; easing.type: Easing.InOutSine }
                    NumberAnimation { from: 1; to: 0; duration: 1000; easing.type: Easing.InOutSine }
                }
                Repeater {
                    model: meter.dots ? 16 : 1
                    Rectangle {
                        id: segment
                        required property int index
                        width: meter.dots ? meter.height : meter.width
                        height: meter.height
                        x: index * (meter.width - width) / 15
                        radius: height / 2
                        color: panel.draft.contrast === "1" ? "#606060" : "#323945"
                        Rectangle {
                            x: meter.dots ? 0 : meter.width * meter.start
                            width: meter.dots ? segment.width : meter.width * meter.span
                            height: meter.height
                            radius: height / 2
                            color: preview.accent
                            visible: !meter.dots || ((segment.index + 0.5) / 16 >= meter.start &&
                                                     (segment.index + 0.5) / 16 < meter.start + meter.span)
                        }
                    }
                }
            }
            Line {
                text: panel.keypadDemo ? "" : [panel.sample === 0 && (panel.draft.kernel === "1" || panel.technical) ? "7.4.0-18-senemos-development" : "",
                       panel.draft.slot === "1" || panel.technical ? i18nd("uke-control-qt", "Slot A") : "",
                       panel.draft.battery === "1" ? "🔋 82%" : ""].filter(Boolean).join(" · ")
            }
            Line { text: panel.sample === 3 && panel.draft.errors === "1" ? i18nd("uke-control-qt", "Check the update log.") : "" }
        }
    }
    FormCard.FormCard {
        enabled: !panel.controller.busy
        component Choice: FormCard.FormComboBoxDelegate {
            required property string key
            required property var values
            currentIndex: Math.max(0, values.indexOf(panel.draft[key]))
            onActivated: index => panel.choose(key, values[index])
        }
        Choice {
            key: "profile"
            text: i18nd("uke-control-qt", "Profile")
            values: ["simple", "normal", "technical"]
            model: [i18nd("uke-control-qt", "Simple"), i18nd("uke-control-qt", "Informative"), i18nd("uke-control-qt", "Technical")]
        }
        Choice {
            key: "logo"
            text: i18nd("uke-control-qt", "Logo")
            values: ["auto", "fedora"]
            model: [i18nd("uke-control-qt", "Automatic"), "Fedora"]
        }
        Choice {
            key: "accent"
            text: i18nd("uke-control-qt", "Accent")
            values: ["blue", "teal", "violet"]
            model: [i18nd("uke-control-qt", "Blue"), i18nd("uke-control-qt", "Teal"), i18nd("uke-control-qt", "Violet")]
        }
        Choice {
            key: "bar"
            text: i18nd("uke-control-qt", "Progress")
            values: ["line", "dots"]
            model: [i18nd("uke-control-qt", "Line"), i18nd("uke-control-qt", "Dots")]
        }
        Repeater {
            model: [
                ["motion", i18nd("uke-control-qt", "Allow motion")],
                ["fade", i18nd("uke-control-qt", "Fade between screens")],
                ["large", i18nd("uke-control-qt", "Large text")],
                ["contrast", i18nd("uke-control-qt", "High contrast")],
                ["battery", i18nd("uke-control-qt", "Battery level")],
                ["stages", i18nd("uke-control-qt", "Stage names")],
                ["percent", i18nd("uke-control-qt", "Progress percentage")],
                ["kernel", i18nd("uke-control-qt", "Kernel version")],
                ["slot", i18nd("uke-control-qt", "Boot slot")],
                ["errors", i18nd("uke-control-qt", "Error hints")]
            ]
            delegate: FormCard.FormSwitchDelegate {
                required property var modelData
                text: modelData[1]
                checked: panel.draft[modelData[0]] === "1"
                onToggled: panel.choose(modelData[0], checked ? "1" : "0")
            }
        }
    }
    Note { text: i18nd("uke-control-qt", "These settings apply system-wide. Early startup uses the next boot image built with these settings. Saving leaves both boot slots untouched.") }
    Note {
        visible: text.length > 0
        text: ({
            saved: i18nd("uke-control-qt", "Startup screen settings saved."),
            verify: i18nd("uke-control-qt", "Could not verify the saved settings."),
            unavailable: i18nd("uke-control-qt", "Preview only. Startup settings are unavailable."),
            restart: i18nd("uke-control-qt", "Restart requested."),
            refused: i18nd("uke-control-qt", "Request cancelled or refused.")
        })[panel.controller.message] || ""
    }
    Controls.Button {
        objectName: "saveSplash"
        text: i18nd("uke-control-qt", "Save startup screen")
        enabled: panel.controller.writable && !panel.controller.busy && panel.dirty
        onClicked: panel.controller.apply(panel.draft)
    }
    FormCard.FormCard {
        enabled: !panel.controller.busy
        FormCard.FormButtonDelegate {
            text: i18nd("uke-control-qt", "Restart into Recovery…")
            enabled: panel.controller.canRestart("recovery")
            onClicked: panel.ask("recovery")
        }
        FormCard.FormButtonDelegate {
            text: i18nd("uke-control-qt", "Restart into Fastboot…")
            enabled: panel.controller.canRestart("bootloader")
            onClicked: panel.ask("bootloader")
        }
    }
    Kirigami.PromptDialog {
        id: confirmation
        title: panel.target === "recovery" ? i18nd("uke-control-qt", "Restart into Recovery?") : i18nd("uke-control-qt", "Restart into Fastboot?")
        subtitle: i18nd("uke-control-qt", "Save your work before restarting. Unsaved changes will be lost.")
        standardButtons: Kirigami.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nd("uke-control-qt", "Restart now")
                onTriggered: {
                    confirmation.close()
                    panel.controller.restart(panel.target)
                }
            }
        ]
    }
}
