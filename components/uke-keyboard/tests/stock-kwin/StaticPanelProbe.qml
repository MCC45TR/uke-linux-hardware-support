import QtQuick
import "../../qml" as Uke

Uke.KeyboardPanel {
    id: panel
    staticTouch: false

    function control(item, name) {
        if (item.objectName === name)
            return item
        for (const child of item.children) {
            const match = control(child, name)
            if (match)
                return match
        }
        return null
    }

    Timer {
        interval: 75
        running: true
        repeat: true
        property bool started: false
        onTriggered: {
            if (!started && panel.keyboardKnown && !panel.sessionLocked
                    && Qt.application.screens.some(output => output.name === "Virtual-0")) {
                started = panel.nativeBridge.setDesktopInput(true)
                if (started)
                    panel.setStaticOutput("Virtual-0", false)
            }
            const window = panel.control(panel.contentItem, "static-keyboard-loader")?.item
            if (!window || !window.visible)
                return
            const names = ["pc-key-63", "pc-touchpad", "leave-static-keyboard"]
            const items = names.map(name => panel.control(window.contentItem, name))
            if (items.some(item => !item || item.width < 1 || item.height < 1))
                return

            const points = []
            for (const item of items) {
                const point = item.mapToItem(window.contentItem, item.width / 2, item.height / 2)
                points.push(Math.round(point.x), Math.round(point.y))
            }
            window.normalRequested.connect(() => {
                panel.nativeBridge.setDesktopInput(false)
                panel.setStaticOutput("", false)
                console.warn("UKE_STATIC_PANEL_NORMAL")
            })
            console.warn("UKE_STATIC_PANEL", window.screen.name, window.width, window.height, points.join(" "))
            stop()
        }
    }
}
