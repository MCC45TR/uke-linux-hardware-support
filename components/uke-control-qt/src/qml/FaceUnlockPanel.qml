// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

SettingsSection {
    id: panel
    required property var settings
    required property bool readOnly
    readonly property var enrollment: settings.faceUnlock
    heading: i18n("Face unlock")

    Component.onCompleted: settings.runFaceUnlock("status")

    SettingsNote {
        text: i18n("Unlock your Plasma session with the front camera. Your face template is stored on this device. Use your password whenever face verification is unavailable.")
    }
    SettingsNote {
        text: i18n("The RGB camera has limited protection against photos and videos. Use your password if you need stronger protection.")
    }
    SafeText {
        text: i18n("Enrollment")
        description: panel.enrollment.busy ? i18n("Working…")
            : !panel.enrollment.available ? i18n("Unavailable")
            : panel.enrollment.enrolled ? i18n("Face enrolled") : i18n("Off")
    }
    Kirigami.InlineMessage {
        Layout.fillWidth: true
        visible: text.length > 0
        text: panel.enrollment.message || ""
    }
    FormCard.FormButtonDelegate {
        text: panel.enrollment.enrolled ? i18n("Enroll again") : i18n("Enroll face")
        enabled: !panel.readOnly && panel.enrollment.available && !panel.enrollment.busy
        onClicked: panel.review.open()
    }
    FormCard.FormButtonDelegate {
        text: i18n("Remove face and turn off")
        visible: !!panel.enrollment.enrolled
        enabled: !panel.readOnly && !panel.enrollment.busy
        onClicked: panel.settings.runFaceUnlock("remove")
    }
    readonly property FormCard.FormCardDialog review: FormCard.FormCardDialog {
        parent: Controls.Overlay.overlay
        title: i18n("Enroll face")
        width: Math.min(parent.width - 2 * Kirigami.Units.largeSpacing, Kirigami.Units.gridUnit * 27)
        standardButtons: Controls.Dialog.Cancel
        SettingsNote {
            text: i18n("Look at the front camera in even light after authentication.")
        }
        FormCard.FormButtonDelegate {
            text: i18n("Authenticate and enroll")
            onClicked: {
                panel.review.close()
                panel.settings.runFaceUnlock("enroll")
            }
        }
    }
}
