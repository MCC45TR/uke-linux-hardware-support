import QtQuick
import QtQuick.VirtualKeyboard.Settings

VirtualKeyboardProbe {
    requestedLocale: ""
    selectTurkishF: true

    Connections {
        target: VirtualKeyboardSettings
        function onLocaleChanged() {
            console.warn("UKE_PLASMA_LOCALE", VirtualKeyboardSettings.locale)
        }
    }
}
