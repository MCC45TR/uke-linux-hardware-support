import QtQuick

VirtualKeyboardProbe {
    id: panel
    geometryReady: !padProbe.running

    Timer {
        id: padProbe
        interval: 80
        running: true
        repeat: true
        onTriggered: {
            const pad = panel.findKey(panel.contentItem, item => item.objectName === "pc-touchpad")
            if (panel.inputPanel.active && pad && pad.height >= 30
                    && panel.reportPosition(pad, "UKE_MIRROR_PAD"))
                stop()
        }
    }
}
