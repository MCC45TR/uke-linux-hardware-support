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
    readonly property int accepted: enrollment.accepted || 0
    heading: i18n("Face unlock")

    Component.onCompleted: settings.runFaceUnlock("status")
    Component.onDestruction: if (settings) settings.cancelFaceEnrollment()

    SettingsNote {
        visible: !panel.capturing
        text: i18n("Unlock Plasma with the front camera. Follow the prompts to blink and turn your head. Your face template stays on this device.")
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

    FormCard.AbstractFormDelegate {
        visible: panel.capturing
        background: null
        focusPolicy: Qt.NoFocus

        contentItem: ColumnLayout {
            spacing: Kirigami.Units.mediumSpacing

            Rectangle {
                id: preview
                objectName: "faceEnrollmentPreview"
                readonly property bool hasFrame: !!panel.enrollment.preview
                Layout.alignment: Qt.AlignHCenter
                Layout.preferredWidth: Math.min(parent.width, Kirigami.Units.gridUnit * 25)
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
                        anchors.centerIn: parent
                        width: parent.width * 0.56
                        height: parent.height * 0.76
                        radius: Kirigami.Units.largeSpacing
                        color: "transparent"
                        border.width: 2
                        border.color: panel.enrollment.insideGuide ? Kirigami.Theme.positiveTextColor : "white"
                    }
                }

                Controls.BusyIndicator {
                    anchors.centerIn: parent
                    running: preview.visible && !preview.hasFrame
                    visible: running
                }
            }

            Controls.Label {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                Accessible.role: Accessible.StatusBar
                text: panel.enrollment.instructions || ""
            }
            Controls.ProgressBar {
                id: progress
                objectName: "faceEnrollmentProgress"
                Layout.fillWidth: true
                from: 0
                to: 5
                value: panel.accepted
                indeterminate: panel.capturing && !preview.hasFrame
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
                text: i18n("%1 of %2 steps complete", panel.accepted, 5)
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
        text: panel.enrollment.outcome === "error" ? i18n("Try again")
            : panel.enrollment.enrolled ? i18n("Enroll again") : i18n("Enroll face")
        visible: !panel.capturing
        enabled: !panel.readOnly && panel.enrollment.available && !panel.enrollment.busy
        onClicked: panel.settings.runFaceUnlock("enroll")
    }
    FormCard.FormButtonDelegate {
        text: i18n("Remove face and turn off")
        visible: !!panel.enrollment.enrolled && !panel.capturing
        enabled: !panel.readOnly && !panel.enrollment.busy
        onClicked: panel.settings.runFaceUnlock("remove")
    }
}
