import QtQuick
import QtTest
import "../../src/qml" as Uke

TestCase {
    id: test
    name: "WetTouchControl"
    visible: true
    width: 1180
    height: 860
    when: windowShown

    function i18n(value) { return value }
    function i18nc(context, value, arg) { return value.replace("%1", arg) }

    property QtObject backend: QtObject {
        property bool readOnly: false
        property bool simulation: false
    }

    QtObject {
        id: fake
        property var desktopDisplay: status(false, false, false)
        property var displayResources: ({read: false, available: false})
        property var topic: ({changes: []})
        property var requests: []
        property int scanRequests: 0
        property QtObject miracast: QtObject {
            property bool visibilityAvailable: true
            property bool announced: false
            property bool androidAutoAvailable: false
            property bool androidAutoActive: false
            property bool scanning: false
            property bool receiving: false
            property bool sharing: false
            property string status: ""
            property var receivers: []

            function stop() {
                scanning = false
            }
            function disconnectReceiver() {
                sharing = false
            }
        }

        function status(supported, active, pending) {
            return {
                manualBrightness: -1, available: false, ambientP3: false, overlayAvailable: false,
                liveVrr: false, dscSharing: false, message: "", busy: pending,
                wetTouchAvailable: supported, wetTouchEnabled: active
            }
        }

        function rotationStatus(policy, supported, pending) {
            return Object.assign(status(false, false, pending), {
                available: true, rotation: policy === "always",
                rotationPolicy: policy, tabletRotationSupported: supported
            })
        }

        function nativeLinks() { return [] }
        function findMiracastSources(visible) {
            miracast.announced = visible
            miracast.receiving = true
            miracast.scanning = true
        }
        function findMiracast() {
            miracast.receiving = false
            scanRequests++
            miracast.scanning = true
        }
        function connectMiracast(receiver, mode) {
            requests.push([receiver, mode])
            miracast.sharing = true
        }
        function setDisplayPreference(id, value) {
            requests.push([id, value])
            desktopDisplay = id === "desktop.rotation"
                ? rotationStatus(desktopDisplay.rotationPolicy, desktopDisplay.tabletRotationSupported, true)
                : status(true, desktopDisplay.wetTouchEnabled, true)
        }
    }

    Uke.DisplayPreferencesPanel {
        id: panel
        anchors.fill: parent
        settings: fake
        appWindow: test
    }

    function test_routedSections() {
        fake.requests = []
        fake.desktopDisplay = fake.status(true, false, false)
        fake.scanRequests = 0
        const controls = {
            brightness: "screenBrightness", wireless: "findMiracast", touch: "wetTouchFilter",
            refresh: "rotationLegacy", performance: "displayOverlay"
        }
        for (const section of Object.keys(controls)) {
            panel.sectionId = section
            for (const key of Object.keys(controls))
                tryCompare(findChild(panel, controls[key]), "visible", key === section)
        }
        compare(fake.requests.length, 0)
        compare(fake.scanRequests, 0)
        panel.sectionId = ""
    }

    function test_wirelessDisplay() {
        test.backend.readOnly = false
        test.backend.simulation = false
        fake.scanRequests = 0
        const item = findChild(panel, "findMiracast")
        verify(item)
        tryCompare(item, "enabled", true)
        item.forceActiveFocus(Qt.TabFocusReason)
        tryCompare(item, "activeFocus", true)
        keyClick(Qt.Key_Space)
        compare(fake.scanRequests, 1)
        compare(panel.miracast.scanning, true)
        mouseClick(item)
        compare(fake.scanRequests, 1)
        compare(panel.miracast.scanning, false)
        test.backend.readOnly = true
        tryCompare(item, "enabled", false)
        test.backend.readOnly = false
        test.backend.simulation = true
        tryCompare(item, "enabled", false)
        test.backend.simulation = false
    }

    function test_wirelessVisibility() {
        const announce = findChild(panel, "announceMiracast")
        verify(announce)
        announce.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Space)
        compare(fake.miracast.announced, true)
        compare(announce.enabled, false)
        fake.miracast.stop()
        fake.miracast.receiving = false
        fake.miracast.announced = false
    }

    function test_wirelessReceiver() {
        fake.requests = []
        const start = findChild(panel, "findMiracastSources")
        verify(start)
        start.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Space)
        compare(fake.miracast.receiving, true)
        compare(fake.miracast.announced, false)
        compare(findChild(panel, "findMiracast").enabled, false)
        fake.miracast.receivers = [{name: "Phone", path: "/source/1"}]
        const source = findChild(panel, "miracastReceiver")
        tryCompare(findChild(panel, "miracastMode"), "visible", false)
        source.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Space)
        compare(fake.requests[0], ["/source/1", "sink"])
        fake.miracast.receivers = []
        fake.miracast.disconnectReceiver()
        fake.miracast.stop()
        fake.miracast.receiving = false
    }

    function test_wirelessSharingModes() {
        fake.requests = []
        fake.miracast.receivers = [{name: "Samsung M7", path: "/receiver/1"}]
        const mode = findChild(panel, "miracastMode")
        const receiver = findChild(panel, "miracastReceiver")
        const disconnect = findChild(panel, "disconnectMiracast")
        verify(mode && receiver && disconnect)
        receiver.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Space)
        compare(fake.requests[0], ["/receiver/1", "mirror"])
        tryCompare(disconnect, "visible", true)
        mouseClick(disconnect)
        tryCompare(receiver, "enabled", true)
        mode.currentIndex = 1
        receiver.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Space)
        compare(fake.requests[1], ["/receiver/1", "extend"])
        mouseClick(disconnect)
        fake.miracast.receivers = []
        mode.currentIndex = 0
    }

    function test_tabletRotation() {
        test.backend.readOnly = false
        test.backend.simulation = false
        fake.requests = []
        const picker = findChild(panel, "rotationPolicy")
        const legacy = findChild(panel, "rotationLegacy")
        verify(picker && legacy)

        fake.desktopDisplay = fake.rotationStatus("inTabletMode", false, false)
        tryCompare(picker, "visible", false)
        tryCompare(legacy, "enabled", true)
        compare(fake.requests.length, 0)

        fake.desktopDisplay = fake.rotationStatus("always", true, false)
        tryCompare(legacy, "visible", false)
        tryCompare(picker, "enabled", true)
        compare(picker.displayText, "Always")
        picker.activated(1)
        tryCompare(picker, "enabled", false)
        compare(picker.displayText, "Always")
        compare(fake.requests, [["desktop.rotation", "tablet"]])

        fake.desktopDisplay = fake.rotationStatus("inTabletMode", true, false)
        tryCompare(picker, "displayText", "Only in tablet mode")
        compare(fake.requests.length, 1)
        picker.activated(2)
        compare(fake.requests[1], ["desktop.rotation", "off"])

        fake.desktopDisplay = fake.rotationStatus("never", true, false)
        tryCompare(picker, "displayText", "Never")
        test.backend.readOnly = true
        tryCompare(picker, "enabled", false)
        picker.activated(0)
        compare(fake.requests.length, 2)
        test.backend.readOnly = false
    }

    function test_wet_setting_data() {
        return [{tag: "wide", width: 1180}, {tag: "narrow", width: 520}]
    }

    function test_wet_setting(data) {
        test.width = data.width
        fake.requests = []
        test.backend.readOnly = false
        fake.desktopDisplay = fake.status(false, false, false)
        const item = findChild(panel, "wetTouchFilter")
        verify(item)
        compare(item.visible, false)
        fake.desktopDisplay = fake.status(true, false, false)
        tryCompare(item, "visible", true)
        compare(item.checked, false)
        mouseClick(item)
        tryCompare(item, "enabled", false)
        compare(fake.requests.length, 1)
        compare(fake.requests[0], ["touch.wet-filter", "1"])
        fake.desktopDisplay = fake.status(true, true, false)
        tryCompare(item, "checked", true)
        tryCompare(item, "enabled", true)
        mouseClick(findChild(item, "checkControl"))
        tryCompare(item, "enabled", false)
        compare(fake.requests.length, 2)
        compare(fake.requests[1], ["touch.wet-filter", "0"])
        fake.desktopDisplay = fake.status(true, true, false)
        tryCompare(item, "checked", true)
        item.forceActiveFocus(Qt.TabFocusReason)
        tryCompare(item, "activeFocus", true)
        keyClick(Qt.Key_Space)
        tryCompare(item, "enabled", false)
        compare(fake.requests.length, 3)
        compare(fake.requests[2], ["touch.wet-filter", "0"])
        fake.desktopDisplay = fake.status(true, false, false)
        tryCompare(item, "checked", false)
        test.backend.readOnly = true
        tryCompare(item, "enabled", false)
    }
}
