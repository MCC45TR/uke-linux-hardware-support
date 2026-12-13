import QtQuick
import "../../qml" as Uke

Uke.KeyboardPanel {
    id: panel

    function locate(item, name) {
        if (!item.visible)
            return null
        if (item.objectName === name)
            return item
        for (const child of item.children) {
            const found = locate(child, name)
            if (found)
                return found
        }
        return null
    }

    Timer {
        interval: 100
        running: true
        repeat: true
        property var positions: null
        onTriggered: {
            const window = panel.floatingWindow
            if (!window || !window.visible || !window.desktop) {
                positions = null
                return
            }
            const names = ["pc-key-42", "pc-key-26", "pc-key-63", "pc-key-29", "pc-key-30",
                           "pc-touchpad", "pc-button-273", "dock-floating-keyboard"]
            const items = names.map(name => panel.locate(window.contentItem, name))
            if (items.some(item => !item) || items[1].caption.length === 0)
                return
            const points = []
            for (const item of items) {
                const point = item.mapToItem(window.contentItem, item.width / 2, item.height / 2)
                points.push(Math.round(window.marginLeft + point.x), Math.round(window.marginTop + point.y))
            }
            const result = items[1].caption + " " + points.join(" ")
            if (result !== positions) {
                positions = result
                console.warn("UKE_PC_POSITIONS", result)
            }
        }
    }
}
