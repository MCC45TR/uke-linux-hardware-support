// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
ColumnLayout {
    id: view
    required property var manager
    required property int seconds
    property bool currentPage: false
    property string group: "thermal"
    property string search: ""
    property string selectedId: ""
    property int shown: 12
    property bool details: false
    readonly property var catalog: manager.sensors.filter(s => (group === "all" || s.group === group) && (s.title + " " + s.id).toLowerCase().includes(search.toLowerCase()))
    readonly property var descriptor: catalog.find(s => s.id === selectedId) || ({})
    readonly property var selectedReading: manager.state.sensorValues ? (manager.state.sensorValues[selectedId] || {}) : ({})
    function choose() { if (!catalog.some(s => s.id === selectedId)) selectedId = catalog.length ? catalog[0].id : "" }
    onCatalogChanged: Qt.callLater(choose)
    onSelectedIdChanged: if (currentPage) manager.selectSensor(selectedId)
    readonly property var features: backend.settings.sensorFeatures
    // Refresh emits settings changes, so wait for the page binding to settle.
    onCurrentPageChanged: if (currentPage) Qt.callLater(activateSensors)
    function activateSensors() {
        if (!currentPage)
            return
        manager.selectSensor(selectedId)
        backend.settings.refreshSensorFeatures()
        backend.settings.refreshMotion()
    }
    Layout.fillWidth: true
    spacing: Kirigami.Units.largeSpacing
    SettingsSection {
        heading: i18n("Sensor selection")
        SafeText { visible: view.details; text: i18n("Sensor observations"); description: i18n("Kernel thermal, hwmon and IIO readings are shown with their source units. Desktop light and motion values may be cached; source sample age can be unknown. A missing reading is never replaced with zero.") }
        FormCard.FormComboBoxDelegate {
            text: i18n("Sensor group")
            model: [{title:i18n("Temperature zones"),value:"thermal"},{title:i18n("Analog and IIO sensors"),value:"iio"},{title:i18n("Hardware monitors"),value:"hwmon"},{title:i18n("Desktop light and motion"),value:"desktop"},{title:i18n("All sensors"),value:"all"}]
            textRole: "title"
            currentIndex: { for (let i=0;i<model.length;++i) if (model[i].value === view.group) return i; return -1 }
            onActivated: index => { view.group = model[index].value; view.shown = 12 }
        }
        FormCard.FormTextFieldDelegate { label: i18n("Find a sensor"); text: view.search; onTextEdited: { view.search = text; view.shown = 12 } }
        FormCard.FormComboBoxDelegate {
            objectName: "sensorSelector"
            text: i18n("Sensor to graph")
            model: view.catalog
            textRole: "title"
            currentIndex: { for (let i=0;i<model.length;++i) if (model[i].id === view.selectedId) return i; return -1 }
            onActivated: index => view.selectedId = model[index].id
        }
        SafeText { visible: view.details; text: i18n("Selected source"); description: view.selectedId }
        SafeText { text: i18n("Current value"); description: view.selectedReading.value !== null && view.selectedReading.value !== undefined ? view.manager.format(view.selectedReading.value, view.descriptor.unit || "") : view.selectedReading.text || i18n("Not reported") }
        SafeText { text: i18n("Source state"); description: view.selectedReading.status || i18n("Not reported") }
        FormCard.FormButtonDelegate { text: view.details ? i18n("Less information") : i18n("More information"); icon.name: themeIcons.names["view-list-details"]; onClicked: view.details = !view.details }
    }
    MetricChart { manager: view.manager; metric: "sensor:" + view.selectedId; heading: view.descriptor.title || i18n("Sensor history"); unit: view.descriptor.unit || ""; seconds: view.seconds }
    readonly property var motion: backend.settings.screenMotion || ({})
    component MotionSwitch: FormCard.FormSwitchDelegate {
        required property string gesture
        objectName: "motion-" + gesture
        checked: view.motion[gesture] === true
        enabled: view.currentPage && !backend.readOnly && view.motion.ready === true && !view.motion.busy
        onToggled: {
            backend.settings.setMotion(gesture, checked)
            checked = Qt.binding(() => view.motion[gesture] === true)
        }
    }
    SettingsSection {
        heading: i18n("Screen gestures")
        MotionSwitch {
            gesture: "lift"
            text: i18n("Lift to wake")
            description: i18n("Lift the tablet from face up to a reading angle to turn on the screen. The lock stays on.")
        }
        MotionSwitch {
            gesture: "hold"
            text: i18n("Keep awake while held")
            description: i18n("After lifting, keep the unlocked screen on for up to two minutes. Lay it flat to end early.")
        }
        SafeText {
            text: i18n("How gestures work")
            description: i18n("Uses tilt, so a stand can also trigger it. Requires an awake system, an open cover and no external display.")
        }
        SafeText { visible: !!view.motion.error; text: view.motion.error || "" }
    }
    component SensorSwitch: FormCard.FormSwitchDelegate {
        required property string sensorKey
        objectName: "ssc-" + sensorKey
        readonly property var entry: view.features.entries[sensorKey] || ({})
        readonly property bool requested: entry.enabled === true
        checked: requested
        enabled: view.currentPage && !backend.readOnly && !view.features.busy && (requested || entry.ready === true)
        readonly property var sample: (view.features.samples || ({}))[sensorKey]
        readonly property string report: !requested || !view.features.snapshot || view.features.busy || backend.readOnly
                ? "" : sample ? i18n("Last report %1 · Raw value %2", sample.sequence, sample.raw)
                              : i18n("No report in this snapshot")
        description: statusText + (report ? "\n" + report : "")
        readonly property string statusText: entry.ready !== true ? i18n("Unavailable on this firmware")
                   : requested && !entry.active ? i18n("Inactive. Turn off and on to rearm.")
                   : entry.active ? i18n("Stream active") : i18n("Available on demand")
        onToggled: {
            backend.settings.setSensorFeature(sensorKey, !requested)
            checked = Qt.binding(() => requested)
        }
    }
    SettingsSection {
        heading: i18n("Motion and proximity")
        SafeText {
            text: i18n("Temporary sensor subscriptions")
            description: i18n("Switches and report reads require administrator access. Motion triggers fire once. SAR values are raw codes with no confirmed distance scale.")
        }
        FormCard.FormButtonDelegate {
            text: view.features.busy ? i18n("Checking sensors…") : i18n("Refresh sensor state")
            enabled: !view.features.busy && view.currentPage
            onClicked: { backend.settings.refreshSensorFeatures(); backend.settings.refreshMotion() }
        }
        FormCard.FormButtonDelegate {
            objectName: "ssc-read-reports"
            text: i18n("Read latest reports")
            description: i18n("Show the first raw value of each enabled sensor’s latest report. Refreshing or leaving this page clears the readings.")
            enabled: view.currentPage && !backend.readOnly && !view.features.busy
                     && Object.values(view.features.entries || ({})).some(row => row.enabled === true)
            onClicked: backend.settings.readSensorSamples()
        }
        SettingsNote { visible: !!view.features.error; text: view.features.error || "" }
        SensorSwitch { sensorKey: "pedometer"; text: i18n("Step counter") }
        SensorSwitch { sensorKey: "device_orient"; text: i18n("Device orientation") }
        SensorSwitch { sensorKey: "tilt"; text: i18n("Tilt detection") }
        SensorSwitch { sensorKey: "sig_motion"; text: i18n("Significant motion") }
        SensorSwitch { sensorKey: "persist_motion_detect"; text: i18n("Persistent motion") }
        SensorSwitch { sensorKey: "persist_stationary_detect"; text: i18n("Stationary detection") }
        SensorSwitch { sensorKey: "sar"; text: i18n("SAR proximity") }
        SensorSwitch { sensorKey: "sar_sensor"; text: i18n("Physical SAR sensor") }
        SensorSwitch { sensorKey: "sar_algo"; text: i18n("SAR algorithm") }
        SensorSwitch { sensorKey: "screen_down"; visible: !!view.features.entries["screen_down"]; text: i18n("Screen facing down") }
        SensorSwitch { sensorKey: "eqm"; visible: !!view.features.entries["eqm"]; text: i18n("EQM sensor") }
        SensorSwitch { sensorKey: "amd"; visible: !!view.features.entries["amd"]; text: i18n("Motion state (AMD)") }
        SensorSwitch { sensorKey: "device_mode"; visible: !!view.features.entries["device_mode"]; text: i18n("Device mode") }
        SensorSwitch { sensorKey: "gyro_rot_matrix"; visible: !!view.features.entries["gyro_rot_matrix"]; text: i18n("Gyroscope rotation matrix") }
    }
    Kirigami.Heading { level: 3; text: i18n("Readings · %1", view.catalog.length) }
    InformationGrid {
        Layout.maximumWidth: Number.POSITIVE_INFINITY
        Layout.margins: 0
        minimumTileWidth: Kirigami.Units.gridUnit * 16
        sections: view.catalog.slice(0, view.shown).map(sensor => {
            const reading = (view.manager.state.sensorValues || {})[sensor.id] || {}
            const value = reading.value !== null && reading.value !== undefined
                ? view.manager.format(reading.value, sensor.unit) : reading.text || ""
            return {
                key: sensor.id,
                title: sensor.title,
                rows: value ? [{title: i18n("Current value"), value: value}] : [],
                note: reading.status || i18n("Waiting to read…")
            }
        })
    }
    FormCard.FormCard {
        visible: view.catalog.length > view.shown
        Layout.fillWidth: true
        FormCard.FormButtonDelegate { text: i18n("Show more sensors"); icon.name: themeIcons.names["view-list-details"]; onClicked: view.shown += 12 }
    }
}
