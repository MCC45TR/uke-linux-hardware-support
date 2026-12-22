pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.VirtualKeyboard

Item {
    id: gesture
    objectName: "keyboard-glide"

    required property var keyboard
    required property var nativePanel
    required property string locale
    required property int request
    required property color accent
    property bool glideEnabled: false
    property bool cursorEnabled: false
    signal started()

    property int touchId: -1
    property real pressedAt: 0
    property real radius: 0
    property point first
    property bool tracking: false
    property bool erasing: false
    property bool selecting: false
    property int steps: 0
    property string selectedText: ""
    property bool space: false
    property bool movingCursor: false
    property real cursorX: 0
    property bool shift: false
    property bool caps: false
    property list<string> keys
    property list<point> points

    anchors.fill: parent
    z: 3

    function isLetter(item) {
        return item && item.visible && item.enabled && item.functionKey === false
            && typeof item.text === "string" && item.text.length === 1
            && item.text.toLowerCase() !== item.text.toUpperCase()
    }

    function lowercase(text) {
        if (locale.startsWith("tr_")) {
            if (text === "İ")
                return "i"
            if (text === "I")
                return "ı"
        }
        return text.toLowerCase()
    }

    function letterCenters() {
        const result = []
        const items = [keyboard]
        while (items.length > 0) {
            const item = items.pop()
            for (const child of item.children)
                items.push(child)
            if (gesture.isLetter(item) && item.width > 0 && item.height > 0) {
                const p = item.mapToItem(parent, item.width / 2, item.height / 2)
                result.push(gesture.lowercase(item.text) + "," + p.x + "," + p.y + ","
                            + Math.min(item.width, item.height) / 2)
            }
        }
        return result
    }

    function begin(touchPoints) {
        cancel()
        if (!enabled || touchPoints.length !== 1)
            return
        const point = touchPoints[0]
        const key = parent.keyOnPoint(point.x, point.y)
        space = cursorEnabled && !!key && key.key === Qt.Key_Space
        erasing = cursorEnabled && key?.key === Qt.Key_Backspace
            && !InputContext.preeditText && nativePanel.beginErase()
        if (!erasing && !space && (!glideEnabled || !gesture.isLetter(key)))
            return
        touchId = point.pointId
        pressedAt = Date.now()
        radius = Math.min(key.width, key.height) / 2
        first = Qt.point(point.x, point.y)
        if (space) {
            cursorX = point.x
            nativePanel.beginKey()
            return
        }
        shift = InputContext.shiftActive
        caps = InputContext.capsLockActive
    }

    function move(touchPoints) {
        if (touchId < 0 || !finger.active || finger.point.id !== touchId)
            return
        const point = touchPoints.find(touch => touch.pointId === touchId)
        if (!point)
            return
        if (erasing) {
            moveErase(point)
            return
        }
        if (space) {
            moveCursor(point)
            return
        }
        if (!tracking) {
            if (Date.now() - pressedAt >= keyboard.pressAndHoldDelay) {
                cancel()
                return
            }
            if (Math.hypot(point.x - first.x, point.y - first.y) <= radius)
                return
            if (!nativePanel.beginGlide()) {
                cancel()
                return
            }
            keys = letterCenters()
            tracking = true
            started()
            InputContext.inputEngine.virtualKeyCancel()
            parent.reset()
            append(first.x, first.y)
        }
        append(point.x, point.y)
    }

    function moveErase(point) {
        const distance = first.x - point.x
        const dy = Math.abs(first.y - point.y)
        const threshold = Math.max(Qt.styleHints.startDragDistance, Math.min(28, radius * 0.75))
        if (!selecting) {
            if (distance < threshold || dy > distance)
                return
            // Take over the existing Qt contact only after a deliberate swipe.
            // Taps and ordinary repeat remain handled by the input engine.
            selecting = true
            InputContext.inputEngine.virtualKeyCancel()
            parent.reset()
            started()
        }
        const stride = Math.max(32, Math.min(68, radius * 1.6))
        const next = dy > Math.max(48, 3 * radius) || distance < threshold * 0.65
            ? 0 : Math.min(32, 1 + Math.max(0, Math.floor((distance - threshold) / stride)))
        if (next === steps)
            return
        steps = next
        selectedText = steps ? nativePanel.previewErase(steps) : ""
    }

    function moveCursor(point) {
        const stepWidth = Math.max(9, Math.min(22, radius / 2))
        const distance = point.x - cursorX
        if (!movingCursor) {
            if (Date.now() - pressedAt < 300 || Math.abs(distance) < stepWidth
                    || Math.abs(point.y - first.y) > Math.abs(distance))
                return
            movingCursor = true
            InputContext.inputEngine.virtualKeyCancel()
            parent.reset()
        }
        const steps = Math.min(12, Math.floor(Math.abs(distance) / stepWidth))
        if (steps === 0)
            return
        if (!nativePanel.navigateEditor(distance < 0 ? Qt.Key_Left : Qt.Key_Right, steps)) {
            cancel()
            return
        }
        cursorX += Math.sign(distance) * steps * stepWidth
    }

    function append(x, y) {
        const previous = points[points.length - 1]
        if (previous && Math.hypot(x - previous.x, y - previous.y) < 2)
            return
        if (points.length >= 96) {
            // Thin early samples while retaining both endpoints and the newest motion.
            points = points.filter((_, index) => index % 2 === 0)
        }
        points.push(Qt.point(x, y))
        if (trail.item)
            trail.item.requestPaint()
    }

    function release(touchPoints) {
        const point = touchPoints.find(touch => touch.pointId === touchId)
        if (!point)
            return
        if (selecting) {
            moveErase(point)
            if (steps && selectedText && nativePanel.refreshErase()) {
                touchId = -1
                selecting = false
                verifyErase.restart()
                return
            }
        } else if (tracking) {
            append(point.x, point.y)
            nativePanel.finishGlide(request, locale, keys, points.map(p => p.x + "," + p.y), shift, caps)
        }
        cancel()
    }

    // Let pending client updates arrive without blocking pointer delivery.
    // Any new contact or change of editor cancels the outstanding swipe.
    Timer {
        id: verifyErase
        interval: 72
        onTriggered: {
            gesture.nativePanel.finishErase(gesture.steps, gesture.selectedText)
            gesture.cancel()
        }
    }

    function cancel() {
        verifyErase.stop()
        touchId = -1
        if (erasing) {
            nativePanel.cancelErase()
            selecting = false
            erasing = false
            selectedText = ""
            steps = 0
        }
        if (space)
            nativePanel.cancelKey()
        space = false
        movingCursor = false
        if (!tracking)
            return
        nativePanel.cancelGlide()
        tracking = false
        points = []
        keys = []
    }

    onEnabledChanged: if (!enabled) cancel()
    onVisibleChanged: if (!visible && erasing) cancel()
    onLocaleChanged: cancel()
    onWidthChanged: if (tracking || space || erasing) cancel()
    onHeightChanged: if (tracking || space || erasing) cancel()

    onCursorEnabledChanged: if (!cursorEnabled && (space || erasing)) cancel()
    Connections {
        target: InputContext.inputEngine
        function onVirtualKeyClicked(key) {
            if (gesture.erasing && key === Qt.Key_Backspace)
                gesture.cancel()
        }
    }

    Loader {
        objectName: "erase-preview"
        parent: gesture.parent.parent
        active: gesture.selecting && gesture.selectedText.length > 0
        z: 6
        x: Math.max(0, gesture.parent.x + gesture.width - width - 8)
        y: gesture.parent.y + 4
        sourceComponent: Rectangle {
            implicitWidth: Math.min(gesture.width - 16, label.implicitWidth + 28)
            implicitHeight: label.implicitHeight + 14
            color: gesture.accent
            radius: height / 4
            Text {
                id: label
                anchors.centerIn: parent
                width: parent.width - 24
                text: gesture.selectedText
                textFormat: Text.PlainText
                elide: Text.ElideMiddle
                horizontalAlignment: Text.AlignHCenter
                color: palette.highlightedText
                font.pixelSize: Math.max(14, Math.min(22, gesture.radius * 0.65))
            }
        }
    }

    PointHandler {
        id: finger
        // Observe the keyboard's own area. A handler on a child causes
        // MultiPointTouchArea to process a mouse press twice.
        parent: gesture.parent
        enabled: gesture.enabled
        acceptedDevices: PointerDevice.TouchScreen
        acceptedPointerTypes: PointerDevice.Finger
        grabPermissions: PointerHandler.TakeOverForbidden
    }

    Connections {
        target: gesture.parent
        enabled: gesture.enabled
        function onPressed(touchPoints) { gesture.begin(touchPoints) }
        function onUpdated(touchPoints) { gesture.move(touchPoints) }
        function onReleased(touchPoints) { gesture.release(touchPoints) }
        function onCanceled() { gesture.cancel() }
    }

    Loader {
        id: trail
        objectName: "keyboard-glide-trail"
        parent: gesture.parent.parent
        x: gesture.parent.x
        y: gesture.parent.y
        width: gesture.width
        height: gesture.height
        z: 5
        active: gesture.tracking
        sourceComponent: Canvas {
            id: canvas
            onPaint: {
                const context = getContext("2d")
                context.reset()
                if (gesture.points.length < 2)
                    return
                context.beginPath()
                context.lineWidth = Math.max(3, gesture.radius / 4)
                context.lineCap = "round"
                context.lineJoin = "round"
                context.strokeStyle = Qt.alpha(gesture.accent, 0.94)
                context.moveTo(gesture.points[0].x, gesture.points[0].y)
                for (let index = 1; index < gesture.points.length; ++index)
                    context.lineTo(gesture.points[index].x, gesture.points[index].y)
                context.stroke()
            }
        }
    }
}
