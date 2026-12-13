import QtQuick
import "../../qml" as Uke

Uke.KeyboardPanel {
    id: panel
    requestedLocale: "en_US"

    onHeightChanged: console.warn("UKE_TOOLS_HEIGHT", height)

    Timer {
        running: true
        interval: 800
        onTriggered: console.warn("UKE_TOOLS_STATE", panel.keyboardKnown, panel.typingKeyboard,
                                  panel.toolsAllowed, panel.height, panel.toolsBar?.suggestions.length ?? 0)
    }
}
