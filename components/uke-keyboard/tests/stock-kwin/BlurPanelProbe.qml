import QtQuick

VirtualKeyboardProbe {
    id: panel
    Timer {
        interval: 80
        running: true
        repeat: true
        onTriggered: {
            const button = panel.findKey(panel.contentItem,
                                         item => item.objectName === "toggle-keyboard-background-blur")
            if (panel.inputPanel.active && panel.reportPosition(button, "UKE_BLUR_BUTTON"))
                stop()
        }
    }
}
