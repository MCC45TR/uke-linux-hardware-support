import QtQuick
import QtQuick.VirtualKeyboard
import QtQuick.VirtualKeyboard.Settings
import "../../qml" as Uke

Uke.KeyboardPanel {
    id: panel
    requestedLocale: "tr_TR"
    property bool selectTurkishF: false
    property bool uppercaseDottedI: false
    property bool globeReported: false
    property bool turkishFReported: false
    property bool shiftReported: false
    property bool geometryReady: true
    property int settleCycles: 0

    function findKey(item, predicate) {
        if (!item.visible)
            return null
        if (item.width > 0 && item.height > 0 && predicate(item))
            return item
        for (const child of item.children) {
            const found = findKey(child, predicate)
            if (found)
                return found
        }
        return null
    }

    function reportPosition(item, message) {
        if (!item)
            return false
        const point = item.mapToItem(panel.contentItem, item.width / 2, item.height / 2)
        if (point.x < 0 || point.x >= panel.width || point.y < 0 || point.y >= panel.height)
            return false
        console.warn(message, Math.round(point.x), Math.round(point.y + panel.screen.height - panel.height))
        return true
    }

    Timer {
        interval: 400
        running: true
        onTriggered: console.warn("UKE_VK_STATE", panel.width, panel.height, panel.visible,
                                  panel.active, panel.inputPanel.active, Qt.inputMethod.visible)
    }

    Timer {
        interval: 80
        running: true
        repeat: true
        onTriggered: {
            if (!panel.geometryReady)
                return
            if (panel.uppercaseDottedI && !InputContext.uppercase) {
                if (panel.inputPanel.active && !panel.shiftReported && ++panel.settleCycles >= 4) {
                    const shift = panel.findKey(panel.inputPanel, item => item.key === Qt.Key_Shift)
                    panel.shiftReported = panel.reportPosition(shift, "UKE_VK_SHIFT")
                }
                return
            }
            if (panel.selectTurkishF && VirtualKeyboardSettings.locale !== "tr_TR@f") {
                if (!panel.inputPanel.active)
                    return
                if (!panel.globeReported) {
                    // Wait for Qt's locale and key geometry bindings to settle.
                    if (++panel.settleCycles < 4)
                        return
                    const globe = panel.findKey(panel.inputPanel, item => item.objectName === "changeLanguageKey")
                    panel.globeReported = panel.reportPosition(globe, "UKE_VK_GLOBE")
                }
                if (!panel.turkishFReported && panel.languageSelector?.opened) {
                    const entry = panel.findKey(panel.languageSelector.contentItem,
                                                 item => item.objectName === "keyboard-language-tr_TR@f"
                                                 && item.text === "Türkçe F")
                    panel.turkishFReported = panel.reportPosition(entry, "UKE_VK_PICK_F")
                }
                return
            }
            const letter = panel.findKey(panel.inputPanel, item => typeof item.key === "number"
                                        && typeof item.text === "string"
                                        && (panel.uppercaseDottedI ? item.text === "İ"
                                                                 : item.text.toLowerCase() === "\u011f"))
            const backspace = panel.findKey(panel.inputPanel, item => item.key === Qt.Key_Backspace)
            if (!panel.inputPanel.active || !letter || !backspace)
                return
            const letterPoint = letter.mapToItem(panel.contentItem, letter.width / 2, letter.height / 2)
            const erasePoint = backspace.mapToItem(panel.contentItem, backspace.width / 2, backspace.height / 2)
            if (letterPoint.x <= 0 || letterPoint.x >= panel.width
                || erasePoint.x <= 0 || erasePoint.x >= panel.width)
                return
            const bottomOffset = panel.screen.height - panel.height
            console.warn("UKE_VK_KEYS", Math.round(letterPoint.x), Math.round(letterPoint.y + bottomOffset),
                         Math.round(erasePoint.x), Math.round(erasePoint.y + bottomOffset))
            stop()
        }
    }
}
