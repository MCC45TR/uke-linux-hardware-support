// SPDX-License-Identifier: MIT
pragma Singleton
import QtQuick
import "../../../../.." as Uke

QtObject {
    readonly property Uke.PlasmaPreferences preferences: Uke.PlasmaPreferences {}
    readonly property bool panelFillScreenWidth: preferences.panelFillScreenWidth
    readonly property bool vibrationEnabled: preferences.vibrationEnabled
    readonly property int vibrationMs: preferences.vibrationMs
    // Fedora's Qt Virtual Keyboard omits the optional per-key audio type.
    readonly property bool soundEnabled: false
}
