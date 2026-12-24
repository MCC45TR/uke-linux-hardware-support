// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

ColumnLayout {
    id: panel
    required property var appWindow
    required property var settings
    required property var information
    property bool currentPage: false
    property string sectionId: ""
    function shows(id) { return !sectionId || sectionId === id }
    readonly property bool watchingPower: currentPage && Qt.application.state === Qt.ApplicationActive && shows("power")
    readonly property var charger: settings.chargeTelemetry.state
    onWatchingPowerChanged: settings.setChargingVisible(watchingPower)
    Component.onCompleted: if (watchingPower) settings.setChargingVisible(true)
    Component.onDestruction: if (watchingPower) settings.setChargingVisible(false)
    readonly property var snapshot: settings.chargingThresholds
    readonly property var nightSchedule: settings.nightChargingSchedule
    readonly property var limits: settings.chargingThresholdLimits
    readonly property bool canEdit: snapshot.admitted && !backend.readOnly && !!limits.start && !!limits.end
    readonly property bool hasDraft: draftStart >= 0 || draftStop >= 0
    readonly property int initialStart: limits.start
        ? Math.min(limits.start.maximum, Math.max(limits.start.minimum, snapshot.available ? snapshot.start : 70)) : 0
    readonly property int initialStop: limits.end
        ? Math.min(limits.end.maximum, Math.max(limits.end.minimum, initialStart + 1, snapshot.available ? snapshot.stop : 80)) : 100
    readonly property int start: draftStart >= 0 ? draftStart : initialStart
    readonly property int stop: draftStop >= 0 ? draftStop : initialStop
    readonly property bool hasChange: canEdit && hasDraft
        && (snapshot.enabled === false || start !== snapshot.start || stop !== snapshot.stop)
    readonly property string savedKey: [snapshot.available, snapshot.enabled, snapshot.start, snapshot.stop].join("/")
    property int draftStart: -1
    property int draftStop: -1

    onSavedKeyChanged: {
        draftStart = -1;
        draftStop = -1;
    }

    spacing: Kirigami.Units.largeSpacing

    InformationGrid {
        objectName: "informationTiles"
        Layout.maximumWidth: Number.POSITIVE_INFINITY
        Layout.margins: 0
        sections: !panel.sectionId ? panel.information.filter(section => section.id === "battery.status") : []
    }

    Kirigami.AbstractCard {
        visible: panel.shows("limits")
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        padding: Kirigami.Units.largeSpacing + Kirigami.Units.smallSpacing
        showClickFeedback: false
        focusPolicy: Qt.NoFocus
        Accessible.role: Accessible.Grouping
        Accessible.name: i18n("Charging thresholds")

        contentItem: ColumnLayout {
            spacing: Kirigami.Units.mediumSpacing

            Kirigami.Heading {
                Layout.fillWidth: true
                level: 3
                text: i18n("Charging thresholds")
                wrapMode: Text.Wrap
            }

            TileGrid {
                minimumTileWidth: Kirigami.Units.gridUnit * 22
                Repeater {
                    model: [
                        {
                            key: "start",
                            name: i18n("Resume charging"),
                            description: i18n("Charging resumes below this level.")
                        },
                        {
                            key: "stop",
                            name: i18n("Pause charging"),
                            description: i18n("Charging stops when the battery reaches this level.")
                        }
                    ]

                    delegate: ColumnLayout {
                        id: field
                        required property var modelData
                        readonly property bool isStart: modelData.key === "start"
                        readonly property int percent: panel.canEdit
                            ? (isStart ? panel.start : panel.stop) : panel.snapshot[modelData.key]
                        readonly property string percentLabel: panel.canEdit || panel.snapshot.available
                            ? i18nc("percentage", "%1%", percent) : i18n("Not reported")
                        Layout.fillWidth: true
                        Layout.alignment: Qt.AlignTop
                        spacing: Kirigami.Units.smallSpacing

                        RowLayout {
                            Layout.fillWidth: true
                            Controls.Label {
                                Layout.fillWidth: true
                                text: field.modelData.name
                                font.weight: Font.DemiBold
                                wrapMode: Text.Wrap
                            }
                            Controls.Label {
                                objectName: "chargePercent_" + field.modelData.key
                                Layout.alignment: Qt.AlignTop
                                font.weight: Font.DemiBold
                                text: field.percentLabel
                            }
                        }
                        Controls.Slider {
                            objectName: "chargeSlider_" + field.modelData.key
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            Layout.minimumHeight: Kirigami.Units.gridUnit * 2
                            from: !panel.canEdit ? 0 : field.isStart ? panel.limits.start.minimum
                                : Math.max(panel.limits.end.minimum, panel.start + 1)
                            to: !panel.canEdit ? 100 : field.isStart
                                ? Math.min(panel.limits.start.maximum, panel.stop - 1) : panel.limits.end.maximum
                            stepSize: 1
                            snapMode: Controls.Slider.SnapAlways
                            value: Math.max(0, field.percent)
                            enabled: panel.canEdit
                            opacity: panel.canEdit || panel.snapshot.available ? 1 : 0
                            Accessible.name: i18nc("charging threshold name and percentage", "%1, %2", field.modelData.name, field.percentLabel)
                            Accessible.description: field.modelData.description
                            onMoved: {
                                if (field.isStart)
                                    panel.draftStart = Math.round(value);
                                else
                                    panel.draftStop = Math.round(value);
                            }
                        }
                        Controls.Label {
                            Layout.fillWidth: true
                            text: field.modelData.description
                            wrapMode: Text.Wrap
                        }
                    }
                }
            }

            Kirigami.Separator {
                Layout.fillWidth: true
            }
            Controls.Label {
                Layout.fillWidth: true
                visible: text.length > 0
                text: {
                    const state = panel.snapshot;
                    if (state.stale)
                        return state.stamp ? i18n("Showing the last available reading from %1.", state.stamp) : i18n("Showing the last available reading.");
                    if (state.applying)
                        return "";
                    if (panel.settings.busy)
                        return i18n("Reading…");
                    if (panel.canEdit)
                        return state.available ? i18n("Choose a start and stop threshold. Both are applied together.")
                            : i18n("Choose a new charging range. The firmware has no saved thresholds.");
                    if (!state.available)
                        return i18n("The device did not report saved charging thresholds.");
                    if (backend.readOnly)
                        return i18n("Read-only session");
                    if (state.profileUnqualified)
                        return i18n("The charging profile for this kernel only allows viewing saved thresholds.");
                    if (!state.admitted)
                        return i18n("This device currently allows you to view saved thresholds only.");
                    return i18n("The installed charging provider does not expose the threshold editor.");
                }
                wrapMode: Text.Wrap
            }
            Controls.Label {
                Layout.fillWidth: true
                visible: panel.snapshot.available && typeof panel.snapshot.enabled === "boolean"
                text: panel.snapshot.physicalStopVerified ? i18n("Charging stopped at the threshold.")
                    : panel.snapshot.enabled ? i18n("The firmware reports thresholds enabled. Physical cutoff has yet to be verified.")
                    : i18n("The firmware reports thresholds disabled.")
                font: Kirigami.Theme.smallFont
                wrapMode: Text.Wrap
            }

            Kirigami.InlineMessage {
                Layout.fillWidth: true
                visible: text.length > 0
                text: panel.snapshot.applyMessage || ""
                type: panel.snapshot.applyFailed ? Kirigami.MessageType.Error : Kirigami.MessageType.Information
            }

            Controls.Button {
                objectName: "reviewChargingThresholds"
                Layout.alignment: Qt.AlignRight
                visible: panel.canEdit
                enabled: panel.hasChange
                text: i18n("Review thresholds")
                onClicked: {
                    const requestedStart = panel.start;
                    const requestedStop = panel.stop;
                    if (panel.hasChange && backend.openAction("charge.thresholds")) {
                        backend.setDraft("start", String(requestedStart));
                        backend.setDraft("end", String(requestedStop));
                        backend.submit();
                    }
                }
            }
        }
    }

    Kirigami.AbstractCard {
        objectName: "nightChargingSchedule"
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        visible: panel.shows("night") && (panel.sectionId === "night" || panel.nightSchedule.reported === true)
        padding: Kirigami.Units.largeSpacing + Kirigami.Units.smallSpacing
        showClickFeedback: false
        focusPolicy: Qt.NoFocus
        Accessible.role: Accessible.Grouping
        Accessible.name: i18n("Night charging schedule")

        contentItem: ColumnLayout {
            spacing: Kirigami.Units.mediumSpacing

            Kirigami.Heading {
                Layout.fillWidth: true
                level: 3
                text: i18n("Night charging schedule")
                wrapMode: Text.Wrap
            }
            Controls.Label {
                objectName: "nightChargingScheduleStatus"
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: {
                    if (panel.nightSchedule.enabled === true) {
                        if (panel.nightSchedule.active === true)
                            return i18n("The schedule is enabled and running.")
                        if (panel.nightSchedule.active === false)
                            return i18n("The schedule is enabled. Its service is stopped.")
                        return i18n("The schedule is enabled.")
                    }
                    if (panel.nightSchedule.available === false)
                        return i18n("The schedule is unavailable.")
                    if (panel.nightSchedule.enabled === false)
                        return i18n("The schedule is disabled.")
                    return i18n("Schedule status is unknown.")
                }
            }
            Kirigami.InlineMessage {
                Layout.fillWidth: true
                visible: panel.nightSchedule.stale === true
                type: Kirigami.MessageType.Warning
                text: i18n("The last reported schedule status could not be refreshed.")
            }
            Controls.Button {
                objectName: "refreshNightChargingSchedule"
                Layout.alignment: Qt.AlignRight
                visible: panel.nightSchedule.stale === true
                enabled: !panel.settings.busy
                text: i18n("Refresh schedule status")
                onClicked: panel.settings.refresh()
            }
            Controls.Button {
                objectName: "configureNightChargingSchedule"
                Layout.alignment: Qt.AlignRight
                visible: !backend.readOnly && panel.nightSchedule.available === true
                enabled: panel.nightSchedule.stale !== true && panel.nightSchedule.reading !== true
                text: i18n("Configure schedule…")
                onClicked: panel.appWindow.openGuide("charge.night-schedule")
            }
            Controls.Button {
                objectName: "disableNightChargingSchedule"
                Layout.alignment: Qt.AlignRight
                visible: !backend.readOnly && panel.nightSchedule.enabled === true
                enabled: panel.nightSchedule.stale !== true && panel.nightSchedule.reading !== true
                text: i18n("Disable schedule…")
                onClicked: {
                    if (panel.appWindow.openGuide("charge.night-schedule")) {
                        backend.setDraft("mode", "off")
                        backend.submit()
                    }
                }
            }
        }
    }

    InformationGrid {
        Layout.maximumWidth: Number.POSITIVE_INFINITY
        Layout.margins: 0
        sections: panel.shows("night")
            ? panel.information.filter(section => section.key === "charging-firmware-mode") : []
    }

    Controls.Button {
        objectName: "reviewNightCharging"
        Layout.alignment: Qt.AlignRight
        visible: panel.shows("night") && !backend.readOnly && panel.information.some(section =>
            section.key === "charging-firmware-mode" && section.nightModeAvailable)
        text: i18n("Set firmware night mode…")
        onClicked: panel.appWindow.openGuide("charge.night")
    }

    InformationGrid {
        Layout.maximumWidth: Number.POSITIVE_INFINITY
        Layout.margins: 0
        sections: panel.shows("health") ? panel.information.filter(section =>
            section.id === "battery.health" || section.id === "battery.cells"
            || (panel.sectionId === "health" && section.id === "battery.status")) : []
    }

    Loader {
        Layout.fillWidth: true
        active: panel.shows("history")
        visible: active
        sourceComponent: Component { BatteryHistoryView {} }
    }

    InformationGrid {
        Layout.maximumWidth: Number.POSITIVE_INFINITY
        Layout.margins: 0
        sections: panel.shows("power") ? [{
            key: "live-adapter",
            title: i18n("Battery and adapter telemetry"),
            previewCount: 5,
            message: panel.charger.message || "",
            rows: panel.charger.rows || [],
            note: [
                panel.settings.supportedChargeProtocols.length
                    ? i18n("Protocols listed by the manufacturer: %1", panel.settings.supportedChargeProtocols.join(", "))
                    : "",
                panel.charger.wired && panel.settings.chargeMiFc2Unavailable
                    ? i18n("This Uke version lacks the authentication support required for MI FC2.0 turbo charging.")
                    : ""
            ].filter(Boolean).join("\n")
        }] : []
    }

    InformationGrid {
        Layout.maximumWidth: Number.POSITIVE_INFINITY
        Layout.margins: 0
        sections: panel.shows("power") ? panel.information.filter(section =>
            ["charging-pd-contract", "charging-protection"].includes(section.key)) : []
    }

    InformationGrid {
        Layout.maximumWidth: Number.POSITIVE_INFINITY
        Layout.margins: 0
        sections: panel.shows("wake") ? panel.information.filter(section =>
            ["overview.sleep", "wake.status"].includes(section.id)) : []
    }
}
