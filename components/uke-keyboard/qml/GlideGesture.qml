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
    property bool verticalCursor: false
    property bool eraseEnabled: true
    property bool interrupted: false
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
    property bool vertical: false
    property real cursorPosition: 0
    property point previous
    property real pitch: 0
    property bool sampled: false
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
        // pressed() contains only the newly pressed fingers. Do not treat
        // the second thumb as a new single-finger gesture.
        const overlap = touchId >= 0
        cancel()
        if (!enabled || interrupted || overlap || touchPoints.length !== 1)
            return
        const point = touchPoints[0]
        const key = parent.keyOnPoint(point.x, point.y)
        space = cursorEnabled && !!key && key.key === Qt.Key_Space
        erasing = eraseEnabled && cursorEnabled && key?.key === Qt.Key_Backspace
            && !InputContext.preeditText && nativePanel.beginErase()
        if (!erasing && !space && (!glideEnabled || !gesture.isLetter(key)))
            return
        touchId = point.pointId
        pressedAt = Date.now()
        radius = Math.min(key.width, key.height) / 2
        first = Qt.point(point.x, point.y)
        if (space) {
            vertical = false
            nativePanel.beginKey()
            return
        }
        pitch = Math.max(key.width, key.height)
        previous = first
        sampled = false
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
        // A genuine stroke crosses a key edge with intermediate samples.
        // Do not turn jitter or a discontinuous digitizer jump into a word.
        const step = Math.hypot(point.x - previous.x, point.y - previous.y)
        if (step > 2.25 * pitch) {
            cancel()
            return
        }
        if (!tracking) {
            if (Date.now() - pressedAt >= keyboard.pressAndHoldDelay) {
                cancel()
                return
            }
            if (step < Math.max(2, radius * 0.15))
                return
            const travel = Math.hypot(point.x - first.x, point.y - first.y)
            if (!sampled || travel < Math.max(Qt.styleHints.startDragDistance, 1.65 * radius)) {
                previous = Qt.point(point.x, point.y)
                sampled = travel >= 0.35 * radius
                return
            }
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
            append(previous.x, previous.y)
        }
        previous = Qt.point(point.x, point.y)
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
        const stride = Math.max(9, Math.min(22, radius / 2))
        if (!movingCursor) {
            const dx = Math.abs(point.x - first.x)
            const dy = Math.abs(point.y - first.y)
            if (Date.now() - pressedAt < 300 || Math.max(dx, dy) < stride)
                return
            vertical = dy > dx
            if (vertical && !verticalCursor)
                return
            cursorPosition = vertical ? first.y : first.x
            movingCursor = true
            InputContext.inputEngine.virtualKeyCancel()
            parent.reset()
        }
        // Lock the axis until release so diagonal drift never changes lines.
        const distance = (vertical ? point.y : point.x) - cursorPosition
        const steps = Math.min(12, Math.floor(Math.abs(distance) / stride))
        if (!steps)
            return
        const key = vertical ? (distance < 0 ? Qt.Key_Up : Qt.Key_Down)
                             : (distance < 0 ? Qt.Key_Left : Qt.Key_Right)
        if (!nativePanel.navigateEditor(key, steps)) {
            cancel()
            return
        }
        cursorPosition += Math.sign(distance) * steps * stride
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
        if (previous && trail.item)
            trail.item.add(previous, x, y)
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
        } else if (tracking && Math.hypot(point.x - previous.x, point.y - previous.y) <= 2.25 * pitch) {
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

    onInterruptedChanged: if (interrupted) cancel()
    onEraseEnabledChanged: if (!eraseEnabled && erasing) cancel()
    onGlideEnabledChanged: if (!glideEnabled && !space && !erasing) cancel()
    onVerticalCursorChanged: if (movingCursor && vertical) cancel()
    onEnabledChanged: if (!enabled) cancel()
    onVisibleChanged: if (!visible) cancel()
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
        function onTouchUpdated(touchPoints) {
            if (touchPoints.length > 1)
                gesture.cancel()
        }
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
        // Each sample dirties only the new segment. Retire the oldest one
        // independently of the thinned recognition path on long strokes.
        sourceComponent: Item {
            id: trace
            readonly property real thickness: Math.max(3, gesture.radius / 4)
            ListModel { id: segments }

            function add(from, x, y) {
                const dx = x - from.x, dy = y - from.y
                if (segments.count >= 96)
                    segments.remove(0)
                segments.append({sx: from.x, sy: from.y, span: Math.hypot(dx, dy),
                                 direction: Math.atan2(dy, dx) * 180 / Math.PI})
            }

            Repeater {
                model: segments
                delegate: Rectangle {
                    id: stroke
                    required property real sx
                    required property real sy
                    required property real span
                    required property real direction
                    height: trace.thickness
                    width: span + height
                    radius: height / 2
                    x: sx - radius
                    y: sy - radius
                    transform: Rotation {
                        origin.x: stroke.radius
                        origin.y: stroke.radius
                        angle: stroke.direction
                    }
                    color: gesture.accent
                    antialiasing: true
                }
            }
        }
    }
}
