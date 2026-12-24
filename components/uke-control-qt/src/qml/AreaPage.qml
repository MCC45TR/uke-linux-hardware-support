// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

FormCard.FormCardPage {
    background: PageSurface {}
    id: page
    objectName: "areaPage"
    required property var appWindow
    property int areaIndex: 0
    readonly property var routes: appWindow.routes
    readonly property var area: routes.category(areaIndex)
    readonly property bool overview: areaIndex === 0
    readonly property var sections: menuSections()

    title: area.title
    actions: [Kirigami.Action {
        text: i18n("Search settings")
        icon.name: themeIcons.names["edit-find"]
        onTriggered: page.appWindow.openSearch()
    }]

    function menuSections() {
        const groups = []
        function group(title, keys, linked = false) {
            const entries = keys.map(key => routes.destination(key)).filter(Boolean)
            if (entries.length) groups.push({title, entries, linked})
        }
        switch (areaIndex) {
        case 2:
            group(i18n("Screen"), ["display/brightness", "display/color", "display/refresh"])
            group(i18n("Touch and motion"), ["display/touch", "sensors/gestures"])
            group(i18n("Connected displays"), ["display/wireless", "usb/external"])
            group(i18n("Lights"), ["flashlight", "led"])
            group(i18n("Video and graphics"), ["display/video", "display/performance", "display/kwin"])
            break
        case 3:
            group(i18n("Devices and networks"), ["usb", "ethernet"])
            group(i18n("Sharing and accessories"), ["remote-desktop", "nfc", "infrared"])
            group(i18n("Developer options"), ["usb/developer"])
            group(i18n("Related settings"), ["usb/external", "usb/locked"], true)
            break
        case 4:
            group(i18n("Audio devices"), ["sound"])
            group(i18n("Media"), ["immersive-media", "hdr-conversion"])
            break
        case 6:
            group(i18n("Updates"), ["updates", "changelog"])
            group(i18n("Startup"), ["kernel", "kernel/startup"])
            group(i18n("About"), ["about", "about-uke"])
            break
        case 7:
            group(i18n("Troubleshooting"), ["system-errors", "diagnostics"])
            group(i18n("Reports"), ["support", "snapshots"])
            group(i18n("Maintenance"), ["recovery", "catalog"])
            break
        case 9:
            group(i18n("Senemos Kernel Manager"), ["manager-overview", "profiles"])
            group(i18n("Processors and memory"), ["cpu", "gpu", "memory"])
            group(i18n("Monitoring"), ["thermal", "sensors"])
            group(i18n("Related settings"), ["diagnostics"], true)
            break
        case 11:
            group("", ["waydroid", "fex-apps", "local-ai"])
            group(i18n("Related settings"), ["profiles"], true)
            break
        case 12:
            group(i18n("Device protection"), ["face-unlock", "usb/locked", "storage/encryption"])
            group(i18n("Related settings"), ["remote-desktop"], true)
            break
        }
        if (!overview)
            group(i18n("KDE System Settings"), Object.keys(routes.entries).filter(key =>
                      key.startsWith("kcm_") && routes.entries[key].area === areaIndex))
        return groups
    }

    ColumnLayout {
        Layout.fillWidth: true
        Layout.maximumWidth: Kirigami.Units.gridUnit * 48
        Layout.alignment: Qt.AlignHCenter
        Layout.margins: Kirigami.Units.largeSpacing
        spacing: Kirigami.Units.largeSpacing * 2

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: backend.simulation || backend.readOnly
            type: Kirigami.MessageType.Information
            text: backend.simulation ? i18n("Simulation — sample data only. Changes are disabled.") : i18n("You can only view settings in this session.")
        }
        Kirigami.Heading {
            visible: page.overview
            Layout.fillWidth: true
            level: 3
            text: i18n("Quick access")
            wrapMode: Text.Wrap
        }
        TileGrid {
            objectName: "quickAccess"
            visible: page.overview
            maximumColumns: 2
            minimumTileWidth: Kirigami.Units.gridUnit * 17
            Repeater {
                model: page.overview ? page.routes.shortcuts : []
                delegate: SettingsTile {
                    required property var modelData
                    objectName: "topic_" + modelData.id
                    text: modelData.title
                    description: modelData.description
                    icon.name: themeIcons.names[modelData.icon] || modelData.icon
                    status: {
                        if (modelData.id === "charging") {
                            const value = backend.settings.chargingThresholds
                            if (value.available && !value.stale && value.enabled === true)
                                return i18n("Saved limits: %1% – %2%", value.start, value.stop)
                        }
                        if (modelData.id === "usb") {
                            const usb = backend.settings.usbProtection
                            if (usb.known && !usb.busy && !usb.error && usb.chargeOnly)
                                return i18n("Charge only")
                        }
                        return ""
                    }
                    onClicked: page.appWindow.openDestination(modelData)
                }
            }
        }
        Repeater {
            model: page.overview && !page.appWindow.wideScreen ? page.routes.groups : []
            delegate: SettingsSection {
                id: homeGroup
                required property var modelData
                heading: modelData.title
                Repeater {
                    model: homeGroup.modelData.areas
                    delegate: FormCard.FormButtonDelegate {
                        required property int modelData
                        readonly property var category: page.routes.category(modelData)
                        objectName: "category_" + category.id
                        text: category.title
                        icon.name: themeIcons.names[category.icon] || category.icon
                        Accessible.name: text
                        onClicked: page.appWindow.showArea(modelData)
                    }
                }
            }
        }
        Repeater {
            model: page.sections
            delegate: SettingsLinks {
                required property var modelData
                appWindow: page.appWindow
                heading: modelData.title
                entries: modelData.entries
                showPath: modelData.linked
            }
        }
    }
}
