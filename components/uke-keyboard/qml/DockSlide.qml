pragma ComponentBehavior: Bound

import QtQuick
import "Motion.js" as Motion
import org.kde.kirigami as Kirigami

Item {
    id: slide

    required property bool allowed
    required property bool presented
    required property bool animate
    signal armed()
    signal dismissed(bool animated)
    readonly property int gripHeight: allowed ? Math.max(18, Kirigami.Units.smallSpacing * 5) : 0
    readonly property bool moving: motion.running || dragging
    property bool dragging: false
    property bool closing: false
    property real displacement: 0
    y: Math.round(height * displacement)

    function reset(offset = 0) {
        retry.stop()
        motion.stop()
        closing = false
        dragging = false
        displacement = offset
    }

    function settle(destination) {
        motion.stop()
        closing = destination === 1
        const distance = Math.abs(destination - displacement)
        if (Kirigami.Units.longDuration <= 0 || distance < 0.001) {
            displacement = destination
            if (closing && presented)
                commit()
            return
        }
        motion.duration = Motion.duration(Kirigami.Units.longDuration * Math.sqrt(distance), slide.Screen.refreshRate)
        motion.easing.type = closing ? Easing.OutQuad : Easing.OutCubic
        motion.to = destination
        motion.start()
    }

    function dismiss() {
        if (!animate || !presented) {
            dismissed(false)
            return
        }
        if (!closing) {
            if (!dragging)
                armed()
            dragging = false
            settle(1)
        }
    }

    function commit() {
        retry.restart()
        dismissed(true)
    }

    // If focus changed during travel, KWin can legitimately keep the panel.
    // Never leave an invisible, input-blocking surface over the new editor.
    Timer {
        id: retry
        interval: 500
        onTriggered: if (slide.presented && slide.closing) slide.settle(0)
    }

    onAnimateChanged: reset(animate && !presented ? 1 : 0)
    onPresentedChanged: {
        retry.stop()
        dragging = false
        if (!animate)
            reset()
        else if (presented)
            settle(0)
        else if (!closing)
            // KWin has already removed focus and input. Only paint the exit.
            settle(1)
    }

    NumberAnimation {
        id: motion
        target: slide
        property: "displacement"
        onFinished: if (slide.closing && slide.animate && slide.presented)
            slide.commit()
    }

    MultiPointTouchArea {
        id: grip
        objectName: "keyboard-slide-grip"
        width: parent.width
        height: slide.gripHeight
        visible: slide.allowed
        minimumTouchPoints: 1
        maximumTouchPoints: 1
        mouseEnabled: true
        Accessible.role: Accessible.Button
        Accessible.name: qsTr("Drag down to hide keyboard")
        Accessible.onPressAction: slide.dismiss()
        property real origin: 0
        property real initialOffset: 0
        onGestureStarted: gesture => gesture.grab()
        onPressed: points => {
            if (!slide.presented || slide.closing)
                return
            // Grab the moving handle where the finger found it.
            motion.stop()
            slide.armed()
            initialOffset = slide.displacement
            origin = points[0].sceneY
            slide.dragging = true
        }
        onUpdated: points => {
            if (slide.dragging)
                slide.displacement = Math.min(1, Math.max(0, initialOffset + (points[0].sceneY - origin) / Math.max(1, slide.height)))
        }
        onReleased: points => {
            if (!slide.dragging)
                return
            if (slide.displacement >= 0.35 && slide.displacement > initialOffset)
                slide.dismiss()
            else {
                slide.dragging = false
                slide.settle(0)
            }
        }
        onCanceled: {
            if (slide.dragging) {
                slide.dragging = false
                slide.settle(0)
            }
        }

        Rectangle {
            anchors.centerIn: parent
            width: Math.min(120, parent.width * 0.22)
            height: Math.max(3, Math.round(parent.height / 5))
            radius: height / 2
            color: slide.dragging ? Kirigami.Theme.highlightColor : Qt.alpha(Kirigami.Theme.textColor, 0.36)
        }
    }
}
