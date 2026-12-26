// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
import org.uke.settings 1.0

SettingsSection {
    id: panel
    required property var settings
    required property bool readOnly
    readonly property var enrollment: settings.faceUnlock
    readonly property bool capturing: !!enrollment.guided && !!enrollment.busy
    readonly property int steps: enrollment.requireMotion === false ? 3 : 5
    readonly property int accepted: enrollment.accepted || 0
    heading: i18n("Face unlock")

    property bool enrollOnReady: false
    Component.onCompleted: settings.runFaceUnlock("status")
    onEnrollmentChanged: {
        if (!enrollOnReady || !enrollment || enrollment.busy || enrollment.available === undefined)
            return
        enrollOnReady = false
        if (!readOnly && enrollment.available === true && enrollment.enrolled === false)
            Qt.callLater(beginEnrollment)
    }
    function beginEnrollment() {
        if (visible && !readOnly && enrollment.available === true && !enrollment.busy && enrollment.enrolled === false)
            settings.runFaceUnlock("enroll")
    }
    Component.onDestruction: if (settings) settings.cancelFaceEnrollment()

    SettingsNote {
        visible: !panel.capturing
        text: i18n("Unlock Plasma with the front camera. Your face template stays on this device.")
    }
    SettingsNote {
        visible: !panel.capturing
        text: i18n("The RGB camera has limited protection against photos and videos. Use your password if you need stronger protection.")
    }
    SafeText {
        visible: !panel.capturing
        text: i18n("Enrollment")
        description: panel.enrollment.busy ? i18n("Working…")
            : !panel.enrollment.available ? i18n("Unavailable")
            : panel.enrollment.enrolled ? i18n("Face enrolled") : i18n("Off")
    }

    FormCard.FormSwitchDelegate {
        objectName: "faceRequireMotion"
        visible: !panel.capturing
        text: i18n("Require movement")
        description: i18n("Blink and turn your head during setup. Blink to unlock. Turning this off makes it easier to fool the camera with a photo or video.")
        enabled: !panel.readOnly && panel.enrollment.available === true && !panel.enrollment.busy
        checked: panel.enrollment.requireMotion !== false
        onToggled: panel.settings.runFaceUnlock(checked ? "require-motion" : "face-only")
    }
    SettingsNote {
        visible: !panel.capturing && panel.steps === 3
        text: i18n("Look directly at the camera. Three matching captures are required. No blink or head turn is needed.")
    }

    FormCard.FormSwitchDelegate {
        objectName: "faceLight"
        visible: !panel.capturing
        text: i18n("Light my face in the dark")
        description: i18n("Brighten the edges of the lock screen during face verification. Custom wallpapers may appear as a solid color until you turn this off.")
        enabled: !panel.readOnly && panel.enrollment.available === true && !panel.enrollment.busy
        checked: panel.enrollment.light === true
        onToggled: panel.settings.runFaceUnlock(checked ? "light-on" : "light-off")
    }
    FormCard.FormSwitchDelegate {
        objectName: "faceBoost"
        visible: !panel.capturing && panel.enrollment.light === true
        text: i18n("Temporarily raise screen brightness")
        description: i18n("If the edges do not provide enough light, raise the entire built-in screen to 35% brightness. Restore the previous level after verification unless you change it.")
        enabled: !panel.readOnly && panel.enrollment.available === true && !panel.enrollment.busy
        checked: panel.enrollment.boost === true
        onToggled: panel.settings.runFaceUnlock(checked ? "boost-on" : "boost-off")
    }

    FormCard.AbstractFormDelegate {
        visible: panel.capturing
        background: null
        focusPolicy: Qt.NoFocus

        contentItem: ColumnLayout {
            spacing: Kirigami.Units.mediumSpacing

            GridLayout {
                id: guide
                Layout.minimumWidth: 0
                Layout.preferredWidth: 0
                Layout.fillWidth: true
                readonly property bool wide: width >= Kirigami.Units.gridUnit * 29
                columns: wide ? 2 : 1
                columnSpacing: Kirigami.Units.largeSpacing
                rowSpacing: Kirigami.Units.mediumSpacing

                Rectangle {
                    id: preview
                    objectName: "faceEnrollmentPreview"
                    readonly property bool hasFrame: !!panel.enrollment.preview
                    Layout.alignment: Qt.AlignHCenter
                    Layout.preferredWidth: Math.min(guide.width * (guide.wide ? 0.60 : 1), Kirigami.Units.gridUnit * 25)
                    Layout.preferredHeight: Math.min(width * 0.75, Kirigami.Units.gridUnit * 16)
                    Layout.fillWidth: false
                    color: "#141414"
                    radius: Kirigami.Units.smallSpacing

                    FaceEnrollmentPreview {
                        id: image
                        readonly property real aspect: panel.enrollment.previewAspect || (4 / 3)
                        width: Math.min(parent.width, parent.height * aspect)
                        height: width / aspect
                        anchors.centerIn: parent
                        visible: preview.hasFrame
                        frame: panel.enrollment.preview || null

                        Rectangle {
                            objectName: "faceFrameBorder"
                            anchors.fill: parent
                            radius: Kirigami.Units.largeSpacing
                            color: "transparent"
                            border.width: 2
                            border.color: panel.enrollment.insideGuide ? Kirigami.Theme.positiveTextColor : "white"
                        }
                    }

                    Kirigami.Icon {
                        objectName: "faceWaitingIcon"
                        anchors.centerIn: parent
                        width: Kirigami.Units.iconSizes.large
                        height: width
                        source: "camera-web"
                        visible: panel.capturing && !preview.hasFrame
                        Accessible.ignored: true
                    }
                }

                GridLayout {
                    Layout.fillWidth: true
                    Layout.alignment: Qt.AlignVCenter
                    columns: guide.wide ? 1 : 2
                    columnSpacing: Kirigami.Units.largeSpacing
                    rowSpacing: Kirigami.Units.mediumSpacing

                    Image {
                        id: figure
                        objectName: "faceInstructionFigure"
                        readonly property string pose: panel.enrollment.figure || "front"
                        readonly property int side: Kirigami.Units.gridUnit * (guide.wide ? 7 : 4)
                        Layout.preferredWidth: side
                        Layout.preferredHeight: side
                        Layout.alignment: Qt.AlignCenter
                        fillMode: Image.PreserveAspectFit
                        sourceSize: Qt.size(side * Screen.devicePixelRatio, side * Screen.devicePixelRatio)
                        source: panel.capturing ? Qt.resolvedUrl("face/" + pose + ".svg") : ""
                        // The instruction follows the user's mirrored view in every locale.
                        mirror: pose === "turn" && panel.enrollment.turnRight === true
                        Accessible.ignored: true
                    }
                    Controls.Label {
                        objectName: "faceInstructionText"
                        font.weight: Font.DemiBold
                        Layout.minimumWidth: 0
                        Layout.preferredWidth: Kirigami.Units.gridUnit * 8
                        Layout.fillWidth: true
                        Layout.alignment: Qt.AlignVCenter
                        horizontalAlignment: guide.wide ? Text.AlignHCenter : Text.AlignLeft
                        wrapMode: Text.WordWrap
                        Accessible.role: Accessible.StatusBar
                        text: panel.enrollment.instructions || ""
                    }
                }
            }
            Controls.ProgressBar {
                id: progress
                objectName: "faceEnrollmentProgress"
                Layout.fillWidth: true
                from: 0
                to: panel.steps
                value: panel.accepted
                indeterminate: false
                Accessible.name: i18n("Face enrollment progress")

                background: Rectangle {
                    implicitHeight: Kirigami.Units.smallSpacing * 2
                    radius: height / 2
                    color: Kirigami.Theme.disabledTextColor
                    opacity: 0.35
                }
                contentItem: Item {
                    implicitHeight: Kirigami.Units.smallSpacing * 2
                    Rectangle {
                        width: parent.width * progress.position
                        height: Kirigami.Units.smallSpacing * 2
                        anchors.verticalCenter: parent.verticalCenter
                        x: progress.mirrored ? parent.width - width : 0
                        radius: height / 2
                        color: Kirigami.Theme.highlightColor
                    }
                }
            }
            Controls.Label {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                text: i18n("%1 of %2 steps complete", panel.accepted, panel.steps)
            }
            Controls.Button {
                Layout.alignment: Qt.AlignHCenter
                enabled: !panel.enrollment.cancelling
                text: i18n("Cancel enrollment")
                onClicked: panel.settings.cancelFaceEnrollment()
            }
        }
    }

    Kirigami.InlineMessage {
        Layout.fillWidth: true
        visible: text.length > 0 && !panel.capturing
        type: panel.enrollment.outcome === "success" ? Kirigami.MessageType.Positive
            : panel.enrollment.outcome === "error" ? Kirigami.MessageType.Error
            : Kirigami.MessageType.Information
        text: panel.enrollment.message || ""
    }
    FormCard.FormButtonDelegate {
        objectName: "faceEnrollmentButton"
        text: panel.enrollment.outcome === "error" ? i18n("Try again")
            : panel.enrollment.enrolled ? i18n("Enroll again") : i18n("Enroll face")
        visible: !panel.capturing
        enabled: !panel.readOnly && panel.enrollment.available === true && !panel.enrollment.busy
        onClicked: panel.settings.runFaceUnlock("enroll")
    }
    FormCard.FormButtonDelegate {
        text: i18n("Remove face and turn off")
        visible: !!panel.enrollment.enrolled && !panel.capturing
        enabled: !panel.readOnly && !panel.enrollment.busy
        onClicked: panel.settings.runFaceUnlock("remove")
    }
}
