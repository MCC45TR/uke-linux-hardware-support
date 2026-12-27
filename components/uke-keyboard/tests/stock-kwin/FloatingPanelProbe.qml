import QtQuick
import "../../qml" as Uke

Uke.KeyboardPanel {
    id: panel
    requestedLocale: "tr_TR"

    function locate(item, predicate) {
        if (item.visible && item.width > 0 && predicate(item))
            return item
        for (const child of item.children) {
            const result = locate(child, predicate)
            if (result)
                return result
        }
        return null
    }

    function point(item) {
        const window = panel.floatingWindow
        const center = item.mapToItem(window.contentItem, item.width / 2, item.height / 2)
        return [Math.round(window.marginLeft + center.x), Math.round(window.marginTop + center.y)]
    }

    Timer {
        interval: 100
        running: true
        repeat: true
        property string previous
        onTriggered: {
            const window = panel.floatingWindow
            if (!window || !window.visible) {
                const slide = panel.locate(panel.contentItem, item => item.objectName === "keyboard-slide")
                if (!panel.dockPresented || !slide || slide.moving || slide.y !== 0)
                    return
                const button = panel.locate(panel.contentItem, item => item.objectName ===
                    (panel.modeMenu?.opened ? "open-floating-keyboard" : "hide-keyboard"))
                if (button && panel.inputPanel.active && previous !== button.objectName) {
                    previous = button.objectName
                    const center = button.mapToItem(panel.contentItem, button.width / 2, button.height / 2)
                    console.warn(panel.modeMenu?.opened ? "UKE_DOCK_FLOAT" : "UKE_DOCK_HIDE", Math.round(center.x), Math.round(center.y + panel.screen.height - panel.height))
                }
                return
            }
            if (window.progress < 1 || window.dismissing || window.moving)
                return
            if (window.resizing) {
                const edge = panel.locate(window.contentItem, item => item.objectName === "resize-edge-" + Qt.RightEdge)
                const accept = panel.locate(window.contentItem, item => item.objectName === "accept-floating-resize")
                const cancel = panel.locate(window.contentItem, item => item.objectName === "cancel-floating-resize")
                if (edge && accept && cancel && previous !== "resize") {
                    previous = "resize"
                    console.warn("UKE_FLOAT_RESIZE", [...panel.point(edge), ...panel.point(accept), ...panel.point(cancel)].join(" "))
                }
                return
            }
            const letter = panel.locate(panel.inputPanel, item => item.text === "ğ")
            const move = panel.locate(window.contentItem, item => item.objectName === "move-floating-keyboard")
            const resize = panel.locate(window.contentItem, item => item.objectName === "resize-floating-keyboard")
            const dock = panel.locate(window.contentItem, item => item.objectName === "dock-floating-keyboard")
            if (!letter || !move || !resize || !dock)
                return
            const geometry = [window.marginLeft, window.marginTop, Math.round(window.width), Math.round(window.height),
                              ...panel.point(letter), ...panel.point(move), ...panel.point(resize), ...panel.point(dock)].join(" ")
            if (previous !== geometry) {
                previous = geometry
                console.warn("UKE_FLOAT_GEOMETRY", geometry)
            }
        }
    }
}
