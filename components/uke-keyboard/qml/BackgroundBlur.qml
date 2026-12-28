pragma ComponentBehavior: Bound

import QtQuick

QtObject {
    id: backdrop

    required property Window targetWindow
    required property var nativePanel
    property bool enabled: false
    property bool active: false
    property int cornerRadius: 0

    function synchronize() {
        const requested = enabled && targetWindow.visible
        active = nativePanel.setBackgroundBlur(targetWindow, requested ? targetWindow.width : 0,
                                                requested ? targetWindow.height : 0, cornerRadius)
    }

    onEnabledChanged: {
        if (enabled)
            Qt.callLater(synchronize)
        else if (targetWindow)
            active = nativePanel.setBackgroundBlur(targetWindow, 0, 0, 0)
    }

    property Connections geometry: Connections {
        target: backdrop.targetWindow
        function onWidthChanged() {
            if (backdrop.enabled)
                Qt.callLater(backdrop.synchronize)
        }
        function onHeightChanged() {
            if (backdrop.enabled)
                Qt.callLater(backdrop.synchronize)
        }
        function onVisibleChanged() {
            if (backdrop.enabled || backdrop.active)
                Qt.callLater(backdrop.synchronize)
        }
    }

    property Connections capability: Connections {
        target: backdrop.nativePanel
        function onBlurCapabilityChanged() {
            if (backdrop.enabled)
                Qt.callLater(backdrop.synchronize)
        }
    }

    Component.onCompleted: {
        if (enabled)
            Qt.callLater(synchronize)
    }
    Component.onDestruction: {
        if (targetWindow && nativePanel && (enabled || active))
            nativePanel.setBackgroundBlur(targetWindow, 0, 0, 0)
    }
}
