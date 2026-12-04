// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Layouts
import org.kde.kirigamiaddons.formcard as FormCard

SettingsSection {
    id: panel
    required property var settings
    readonly property var plan: settings.displayPlan
    property var excluded: []
    readonly property var checkedOutputs: plan.excluded || []
    readonly property bool selectedResult: plan.depth === (depth.currentIndex === 0 ? 8 : 10)
        && checkedOutputs.length === excluded.length && excluded.every(id => checkedOutputs.includes(id))
    readonly property var connectors: plan.canCompare ? (plan.connectors || []) : []
    onConnectorsChanged: excluded = excluded.filter(id => connectors.some(output => output.id === id))
    heading: i18n("Display mode budget")

    FormCard.FormComboBoxDelegate {
        id: depth
        objectName: "displayPlanDepth"
        text: i18n("Colour depth")
        model: [i18n("RGB 8-bit"), i18n("RGB 10-bit")]
        currentIndex: 0
        enabled: !panel.plan.pending
    }
    ColumnLayout {
        Layout.fillWidth: true
        visible: panel.connectors.length > 0
        Repeater {
            model: panel.connectors
            delegate: FormCard.FormCheckDelegate {
                required property var modelData
                objectName: "excludeDisplay-" + modelData.id
                text: i18n("Exclude %1 from this calculation", modelData.name)
                checked: panel.excluded.includes(modelData.id)
                enabled: !panel.plan.pending && !panel.settings.busy
                function toggleExclusion() {
                    if (!enabled) return
                    panel.excluded = panel.excluded.includes(modelData.id)
                        ? panel.excluded.filter(id => id !== modelData.id)
                        : panel.excluded.concat([modelData.id])
                }
                onClicked: toggleExclusion()
                Accessible.onPressAction: toggleExclusion()
                Accessible.onToggleAction: toggleExclusion()
            }
        }
    }
    FormCard.FormButtonDelegate {
        objectName: "displayPlanRequest"
        text: i18n("Check display modes")
        enabled: !panel.settings.busy && !panel.plan.pending
        onClicked: {
            const bits = depth.currentIndex === 0 ? 8 : 10
            if (panel.excluded.length > 0) panel.settings.requestDisplayPlanWithout(bits, panel.excluded)
            else panel.settings.requestDisplayPlan(bits)
        }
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
        text: panel.checkedOutputs.length > 0 ? i18n("All connected displays are excluded from this calculation")
            : i18n("No connected displays reported")
    }
    SafeText {
        visible: panel.selectedResult && panel.plan.available === true && panel.plan.mixers > 0
        text: i18n("Available layer mixers · %1", panel.plan.mixers || 0)
        description: panel.plan.payload || ""
    }
    ColumnLayout {
        Layout.fillWidth: true
        visible: panel.selectedResult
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
}
