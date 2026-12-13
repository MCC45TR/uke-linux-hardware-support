// SPDX-License-Identifier: MIT
import QtCore
import QtQuick

QtObject {
    id: preferences

    property list<string> enabledLocales: []
    property bool soundEnabled: false
    property bool vibrationEnabled: true
    property int vibrationMs: 10
    property bool keyboardNavigationEnabled: false
    property bool autoCapitalizationEnabled: true
    property bool diacriticsPopupEnabled: true
    property int diacriticsHoldThresholdMs: 600
    property bool panelFillScreenWidth: true

    property Settings configuration: Settings {
        location: StandardPaths.writableLocation(StandardPaths.ConfigLocation) + "/plasmakeyboardrc"
    }

    function getBoolean(key, fallback) {
        const value = configuration.value(key, fallback)
        return value === true || value === "true" || value === 1 || value === "1"
    }

    function reload() {
        configuration.sync()
        const locales = configuration.value("enabledLocales", "")
        enabledLocales = (Array.isArray(locales) ? locales : String(locales).split(","))
            .map(locale => locale.trim()).filter(locale => locale.length > 0)
        soundEnabled = getBoolean("soundEnabled", false)
        vibrationEnabled = getBoolean("vibrationEnabled", true)
        const duration = Number(configuration.value("vibrationMs", 10))
        vibrationMs = Number.isFinite(duration) ? Math.max(1, Math.min(100, duration)) : 10
        keyboardNavigationEnabled = getBoolean("keyboardNavigationEnabled", false)
        autoCapitalizationEnabled = getBoolean("autoCapitalizationEnabled", true)
        diacriticsPopupEnabled = getBoolean("diacriticsPopupEnabled", true)
        panelFillScreenWidth = getBoolean("panelFillScreenWidth", true)
        const threshold = Number(configuration.value("diacriticsHoldThresholdMs", 600))
        diacriticsHoldThresholdMs = Number.isFinite(threshold) ? Math.max(100, Math.min(1500, threshold)) : 600
    }

    Component.onCompleted: reload()
}
