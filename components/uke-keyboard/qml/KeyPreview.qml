pragma ComponentBehavior: Bound

import QtQuick
import "Motion.js" as Motion
import org.kde.kirigami as Kirigami

Item {
    id: preview

    required property var keyboard
    required property bool permitted
    property Item numberKey: null
    readonly property Item bubble: keyboard.characterPreview
    readonly property Item currentKey: permitted ? (numberKey || (bubble.visible ? bubble.activeKey : null)) : null
    readonly property Item activeCap: currentKey ? (numberKey ? numberBubble : bubble) : null
    property real growth: 1
    property int pivot: Item.Bottom
    readonly property real magnification: 0.42 + 0.58 * growth

    // Preserve the Breeze delegate, flick characters and Qt's preview rectangle.
    Binding {
        target: preview.bubble
        property: "visible"
        value: false
        when: !preview.permitted || !!preview.numberKey
    }
    Binding {
        target: preview.bubble
        property: "transformOrigin"
        value: preview.pivot
    }
    Binding {
        target: preview.bubble
        property: "scale"
        value: preview.magnification
    }
    Binding {
        target: preview.bubble
        property: "opacity"
        value: preview.growth
    }

    function place() {
        const key = currentKey
        if (!key)
            return
        const item = activeCap
        const p = key.mapToItem(preview, 0, 0)
        const margin = keyboard.style.characterPreviewMargin || 0
        const above = p.y - key.height - margin
        // The top row has no surface above it. Keep the cap inside the
        // keyboard and to the side of the finger in this case.
        const side = p.x + key.width * 2 <= width ? 1 : -1
        pivot = above >= 0 ? Item.Bottom : side > 0 ? Item.Left : Item.Right
        const x = above >= 0 ? p.x : p.x + side * key.width
        const origin = preview.mapToItem(item.parent,
            Math.max(0, Math.min(width - key.width, x)), Math.max(0, above))
        item.x = origin.x
        item.y = origin.y
    }

    onCurrentKeyChanged: {
        motion.stop()
        if (!currentKey || Kirigami.Units.shortDuration === 0)
            growth = 1
        else {
            growth = 0
            motion.start()
        }
        if (currentKey)
            Qt.callLater(place)
    }
    onWidthChanged: if (currentKey) Qt.callLater(place)
    onHeightChanged: if (currentKey) Qt.callLater(place)

    NumberAnimation {
        id: motion
        target: preview
        property: "growth"
        to: 1
        duration: Motion.duration(Kirigami.Units.shortDuration, preview.Window.window?.motionRate)
        easing.type: Easing.OutCubic
    }

    Loader {
        id: numberBubble
        objectName: "number-preview"
        active: preview.permitted && !!preview.numberKey
        visible: active
        width: preview.numberKey?.width ?? 0
        height: preview.numberKey?.height ?? 0
        sourceComponent: preview.keyboard.style?.characterPreviewDelegate ?? null
        transformOrigin: preview.pivot
        scale: preview.magnification
        opacity: preview.growth
        Binding {
            target: numberBubble.item
            property: "text"
            when: !!numberBubble.item
            value: preview.numberKey?.text ?? ""
        }
    }
}
