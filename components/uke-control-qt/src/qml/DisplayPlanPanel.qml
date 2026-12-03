// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Layouts
import org.kde.kirigamiaddons.formcard as FormCard

SettingsSection {
    id: panel
    required property var settings
    readonly property var plan: settings.displayPlan
    readonly property bool selectedResult: plan.depth === (depth.currentIndex === 0 ? 8 : 10)
    heading: i18n("Display mode budget")

    FormCard.FormComboBoxDelegate {
        id: depth
        objectName: "displayPlanDepth"
        text: i18n("Colour depth")
        model: [i18n("RGB 8-bit"), i18n("RGB 10-bit")]
        currentIndex: 0
        enabled: !panel.plan.pending
    }
    FormCard.FormButtonDelegate {
        objectName: "displayPlanRequest"
        text: i18n("Check display modes")
        enabled: !panel.settings.busy
        onClicked: panel.settings.requestDisplayPlan(depth.currentIndex === 0 ? 8 : 10)
    }
    SettingsNote {
        visible: panel.plan.pending === true
        text: i18n("Reading connected display modes…")
    }
    SettingsNote {
        visible: panel.selectedResult && (panel.plan.error || "").length > 0
        text: panel.plan.error || ""
    }
    SettingsNote {
        visible: panel.selectedResult && panel.plan.available === true && (panel.plan.outputs || []).length === 0
        text: i18n("No connected displays reported")
    }
    SafeText {
        visible: panel.selectedResult && panel.plan.available === true && panel.plan.mixers > 0
        text: i18n("Available layer mixers · %1", panel.plan.mixers || 0)
        description: panel.plan.payload || ""
    }
    Repeater {
        model: panel.selectedResult ? (panel.plan.outputs || []) : []
        delegate: ColumnLayout {
            id: output
            required property var modelData
            Layout.fillWidth: true
            SafeText { text: output.modelData.name }
            SettingsNote {
                visible: output.modelData.modes.length === 0
                text: i18n("No cached modes reported")
            }
            Repeater {
                model: output.modelData.modes
                delegate: SafeText {
                    required property var modelData
                    text: modelData.title
                    description: modelData.description
                }
            }
        }
    }
}
