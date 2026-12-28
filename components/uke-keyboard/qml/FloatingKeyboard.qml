pragma ComponentBehavior: Bound

import QtCore
import "Motion.js" as Motion
import org.kde.kirigami as Kirigami
import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts
import org.kde.layershell as LayerShell

Window {
    id: floating
    property bool privateTyping: false

    required property var nativePanel
    required property int heightPercent
    signal optionsRequested(Item key)
    required property var keyboardScreen
    property bool desktop: false
    property bool touchCorrection: true
    property bool sarGrip: false
    property list<string> keycaps
    property list<string> glideWords
    property bool voiceAvailable: false
    property int voiceStatus: 0
    property bool blurEnabled: false
    property real blurOpacity: 0.70
    readonly property bool backgroundBlurActive: backdrop.active
    readonly property alias keyboardHost: keyboardArea
    signal settingsRequested()
    signal dockRequested()
    signal dismissed(bool restoreDock)

    readonly property int inset: 16
    readonly property var output: keyboardScreen ? nativePanel.floatingScreen() : null
    readonly property real motionRate: Motion.rate(output?.refreshRate)
    readonly property rect workArea: output ? output.availableGeometry : Qt.rect(0, 0, Screen.width, Screen.height)
    readonly property int widthLimit: Math.max(1, Math.min(780, workArea.width - 2 * inset))
    readonly property int heightLimit: Math.max(1, workArea.height - 2 * inset)
    readonly property int minimumPanelWidth: Math.min(desktop ? 500 : 300, widthLimit)
    readonly property int minimumPanelHeight: Math.min(desktop ? 210 : 150, heightLimit)
    readonly property int header: 48
    readonly property int gutter: 8
    readonly property Placement placement: desktop ? desktopPlacement : compactPlacement
    readonly property DesktopDeck deck: deckLoader.item as DesktopDeck
    readonly property rect resting: {
        const w = clamp(widthLimit * placement.widthFraction, minimumPanelWidth, widthLimit)
        const h = clamp(placement.savedPercent === heightPercent && placement.heightFraction > 0
                        ? heightLimit * placement.heightFraction : header + gutter + w * heightPercent / 100,
                        minimumPanelHeight, heightLimit)
        return Qt.rect(inset + Math.round(spanX(w) * clampRatio(placement.horizontal)),
                       inset + Math.round(spanY(h) * clampRatio(placement.vertical)), w, h)
    }
    property bool moving: false
    property bool resizing: false
    property int activeEdges: 0
    property rect resizeStart
    readonly property rect gripBounds: activeEdges ? resizeStart : bounds
    property rect draft
    readonly property rect bounds: (moving || resizing) ? draft : resting
    readonly property int marginLeft: bounds.x
    readonly property int marginTop: bounds.y

    function clamp(value, low, high) {
        return Math.round(Math.max(low, Math.min(high, value)))
    }
    function clampRatio(value) { return Math.max(0, Math.min(1, value)) }
    function spanX(w) { return Math.max(0, workArea.width - 2 * inset - w) }
    function spanY(h) { return Math.max(0, heightLimit - h) }

    function savePosition(rect) {
        if (spanX(rect.width))
            placement.horizontal = (rect.x - inset) / spanX(rect.width)
        if (spanY(rect.height))
            placement.vertical = (rect.y - inset) / spanY(rect.height)
    }

    function beginResize() {
        draft = resting
        resizing = true
    }

    function finishResize(accept) {
        if (resizing && accept && draft !== resting) {
            placement.widthFraction = draft.width / widthLimit
            placement.heightFraction = draft.height / heightLimit
            placement.savedPercent = heightPercent
            savePosition(draft)
        }
        resizing = false
        activeEdges = 0
    }

    // Translation is cumulative from the press. Keep the opposite edges fixed.
    function resizeFrom(start, edges, dx, dy) {
        let x = start.x, y = start.y, w = start.width, h = start.height
        if (edges & Qt.LeftEdge) {
            w = clamp(w - dx, minimumPanelWidth, Math.min(widthLimit, x + w - inset))
            x += start.width - w
        } else if (edges & Qt.RightEdge) {
            w = clamp(w + dx, minimumPanelWidth, Math.min(widthLimit, workArea.width - inset - x))
        }
        if (edges & Qt.TopEdge) {
            h = clamp(h - dy, minimumPanelHeight, y + h - inset)
            y += start.height - h
        } else if (edges & Qt.BottomEdge) {
            h = clamp(h + dy, minimumPanelHeight, workArea.height - inset - y)
        }
        draft = Qt.rect(x, y, w, h)
    }

    // KWin can rebase pointer coordinates when the receiving surface moves.
    // Keep only the handle's input surface at the press position. The real
    // keyboard moves via layer margins, without a readback or a second copy.
    property bool popupOpen: false
    // Qt rebases activeTranslation when another finger lands. Keep the
    // original contact in scene coordinates, even as a resize grip moves.
    component PanelDrag: DragHandler {
        target: null
        property point grabOrigin
        property int contactId: -1
        signal displaced(real dx, real dy)
        onActiveChanged: {
            if (active) {
                grabOrigin = centroid.scenePressPosition
                contactId = centroid.id
            }
        }
        onActiveTranslationChanged: {
            if (active && centroid.id === contactId)
                displaced(centroid.scenePosition.x - grabOrigin.x,
                          centroid.scenePosition.y - grabOrigin.y)
        }
    }

    component MoveArea: Item {
        HoverHandler { cursorShape: floating.moving ? Qt.ClosedHandCursor : Qt.OpenHandCursor }
        PanelDrag {
            dragThreshold: 2
            property rect start
            onActiveChanged: {
                if (active) {
                    start = floating.resting
                    floating.draft = start
                    floating.moving = true
                } else if (floating.moving) {
                    floating.savePosition(floating.draft)
                    floating.moving = false
                    if (handle.visible)
                        floating.nativePanel.commitFloatingPosition(handle)
                }
            }
            onDisplaced: (dx, dy) => {
                if (!floating.moving)
                    return
                // Forget travel beyond each screen edge independently. A
                // reversal must move the panel on the very next sample.
                const left = floating.inset, top = floating.inset
                const right = left + floating.spanX(start.width)
                const bottom = top + floating.spanY(start.height)
                const rawX = start.x + dx, rawY = start.y + dy
                const x = floating.clamp(rawX, left, right)
                const y = floating.clamp(rawY, top, bottom)
                if (rawX < left || rawX > right)
                    start.x = x - dx
                if (rawY < top || rawY > bottom)
                    start.y = y - dy
                if (x === floating.draft.x && y === floating.draft.y)
                    return
                floating.draft = Qt.rect(x, y, start.width, start.height)
                floating.nativePanel.commitFloatingPosition(floating)
            }
        }
    }

    component InputHandle: Window {
        transientParent: null
        flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowDoesNotAcceptFocus
        color: "transparent"
        screen: floating.keyboardScreen
        LayerShell.Window.layer: LayerShell.Window.LayerOverlay
        LayerShell.Window.anchors: LayerShell.Window.AnchorTop | LayerShell.Window.AnchorLeft
        LayerShell.Window.exclusionZone: 0
        LayerShell.Window.activateOnShow: false
        LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityNone
        LayerShell.Window.screen: floating.output
    }

    InputHandle {
        id: handle
        // Showing this surface can change its own width synchronously.
        // Only the toolbar decides whether the move target has space.
        visible: Qt.platform.pluginName.startsWith("wayland") && floating.visible
            && floating.progress === 1 && !floating.dismissing && !floating.resizing
            && !floating.popupOpen && moveButton.width > 0
        width: moveButton.width
        height: floating.header
        LayerShell.Window.scope: "uke-floating-handle"
        LayerShell.Window.margins: floating.nativePanel.floatingMargins(
            floating.resting.x + floating.gutter + moveButton.x, floating.resting.y)
        MoveArea { anchors.fill: parent }
    }

    function abortInteraction() {
        moving = false
        resizing = false
        activeEdges = 0
    }
    onWorkAreaChanged: abortInteraction()
    onDesktopChanged: abortInteraction()
    onHeightPercentChanged: abortInteraction()

    title: desktop ? qsTr("Uke PC Keyboard and Touchpad") : qsTr("Uke Floating Keyboard")
    screen: keyboardScreen
    width: bounds.width
    height: bounds.height
    transientParent: null
    flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowDoesNotAcceptFocus
    color: "transparent"

    BackgroundBlur {
        id: backdrop
        cornerRadius: 18
        targetWindow: floating
        nativePanel: floating.nativePanel
        enabled: floating.blurEnabled
    }

    LayerShell.Window.layer: LayerShell.Window.LayerOverlay
    LayerShell.Window.anchors: LayerShell.Window.AnchorTop | LayerShell.Window.AnchorLeft
    LayerShell.Window.exclusionZone: 0
    LayerShell.Window.scope: "uke-floating-keyboard"
    LayerShell.Window.activateOnShow: false
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityNone
    LayerShell.Window.screen: output
    LayerShell.Window.margins: nativePanel.floatingMargins(bounds.x, bounds.y)

    property real progress: 0
    property bool dismissing: false
    property bool returnToDock: false
    function dismiss(restoreDock) {
        if (dismissing)
            return
        abortInteraction()
        returnToDock = restoreDock
        dismissing = true
        transition.travel(progress, 0, transition.travelTime, Easing.InQuad)
    }
    onClosing: event => {
        event.accepted = false
        dismiss(false)
    }
    Component.onCompleted: transition.travel(0, 1, transition.travelTime, Easing.OutCubic)
    FrameMotion {
        id: transition
        readonly property real travelTime: Math.min(150, Kirigami.Units.shortDuration)
        hz: floating.motionRate
        onAdvanced: value => floating.progress = value
        onFinished: if (floating.dismissing) floating.dismissed(floating.returnToDock)
    }

    component Placement: Settings {
        property real horizontal: 0.5
        property real vertical: 0.82
        required property real widthFraction
        property real heightFraction: 0
        property int savedPercent: 0
    }

    Placement {
        id: compactPlacement
        category: "FloatingKeyboard"
        widthFraction: 0.58
    }

    Placement {
        id: desktopPlacement
        category: "PCKeyboardPlacement"
        widthFraction: 0.9
    }

    component HeaderButton: Controls.ToolButton {
        id: action
        Layout.fillHeight: true
        implicitWidth: 40
        focusPolicy: Qt.NoFocus
        background: Rectangle {
            anchors.fill: parent
            anchors.margins: 3
            radius: 9
            color: Qt.alpha(action.palette.windowText, action.down ? 0.17 : action.hovered ? 0.08 : 0)
        }
    }

    component ResizeButton: Controls.Button {
        id: decision
        Layout.fillHeight: true
        Layout.preferredWidth: Math.min(96, (floating.width - 92) / 3)
        focusPolicy: Qt.NoFocus
        palette.buttonText: highlighted ? frame.palette.highlightedText : frame.palette.buttonText
        background: Rectangle {
            radius: 9
            color: decision.highlighted ? frame.palette.highlight : frame.palette.button
            border.color: decision.highlighted ? frame.palette.highlight : frame.palette.mid
            opacity: decision.down ? 0.7 : 1
        }
    }

    Controls.Control {
        id: frame
        width: parent.width
        height: parent.height
        y: 24 * (1 - floating.progress)
        scale: 0.96 + 0.04 * floating.progress
        opacity: floating.progress
        padding: 0
        focusPolicy: Qt.NoFocus

        background: Rectangle {
            radius: backdrop.cornerRadius
            color: backdrop.active ? Qt.alpha(frame.palette.window, floating.blurOpacity) : frame.palette.window
            border.color: floating.resizing ? frame.palette.highlight : frame.palette.mid
            border.width: floating.resizing ? 2 : 1
        }

        contentItem: Item {
            RowLayout {
                id: toolbar
                z: 1
                visible: !floating.resizing
                height: floating.header
                x: floating.gutter
                width: parent.width - 2 * x
                spacing: 2

                HeaderButton {
                    id: moveButton
                    objectName: "move-floating-keyboard"
                    Accessible.name: qsTr("Drag to move keyboard")
                    Layout.fillWidth: true
                    Layout.minimumWidth: 36
                    contentItem: Item {
                        Rectangle {
                            anchors.centerIn: parent
                            width: Math.min(parent.width, 96)
                            height: 6
                            radius: 3
                            color: floating.moving ? frame.palette.highlight : Qt.alpha(frame.palette.windowText, 0.45)
                        }
                    }
                    MoveArea { anchors.fill: parent; enabled: !handle.visible }
                }

                HeaderButton {
                    objectName: "resize-floating-keyboard"
                    icon.name: "transform-scale"
                    icon.source: "icons/resize-width.svg"
                    Accessible.name: qsTr("Resize keyboard")
                    onClicked: floating.beginResize()
                }

                HeaderButton {
                    objectName: "floating-options"
                    readonly property bool protectedLayout: floating.privateTyping && floating.desktop
                    icon.name: protectedLayout ? "object-locked" : "application-menu"
                    icon.source: protectedLayout ? "icons/private-typing.svg" : "icons/menu.svg"
                    Accessible.name: protectedLayout ? qsTr("Private typing · Keyboard options") : qsTr("Keyboard options")
                    Controls.ToolTip.text: Accessible.name
                    Controls.ToolTip.visible: protectedLayout && (hovered || down)
                    onClicked: floating.optionsRequested(this)
                }

                HeaderButton {
                    objectName: "floating-settings"
                    icon.name: "configure"
                    icon.source: "icons/settings.svg"
                    Accessible.name: floating.desktop ? qsTr("PC keyboard settings") : qsTr("Keyboard settings")
                    onClicked: floating.settingsRequested()
                }

                HeaderButton {
                    objectName: "dock-floating-keyboard"
                    icon.name: "input-keyboard-virtual"
                    icon.source: "icons/keyboard-dock.svg"
                    Accessible.name: qsTr("Dock keyboard")
                    onClicked: floating.dockRequested()
                }
            }

            RowLayout {
                visible: floating.resizing
                x: 34
                y: 17
                width: parent.width - 2 * x
                height: 30
                ResizeButton {
                    objectName: "cancel-floating-resize"
                    text: qsTr("Cancel")
                    onClicked: floating.finishResize(false)
                }
                Controls.Label {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    text: floating.bounds.width + " × " + floating.bounds.height
                    elide: Text.ElideRight
                }
                ResizeButton {
                    objectName: "accept-floating-resize"
                    text: qsTr("Done")
                    highlighted: true
                    onClicked: floating.finishResize(true)
                }
            }

            Item {
                id: keyboardArea
                clip: true
                x: floating.gutter
                y: floating.header
                width: Math.max(1, floating.bounds.width - 2 * x)
                height: Math.max(1, floating.bounds.height - y - floating.gutter)

                Loader {
                    id: deckLoader
                    anchors.fill: parent
                    active: floating.desktop
                    sourceComponent: DesktopDeck {
                        nativePanel: floating.nativePanel
                        keycaps: floating.keycaps
                        touchCorrection: floating.touchCorrection && !floating.privateTyping
                        sarGrip: floating.sarGrip && !floating.resizing && !floating.dismissing
                    }
                }
            }

            MultiPointTouchArea {
                width: parent.width
                y: keyboardArea.y
                height: parent.height - y
                // A second contact or a tracking replacement below the
                // handle must not type on the number row during a move.
                visible: floating.resizing || floating.moving
                mouseEnabled: true
            }

            Repeater {
                model: floating.resizing ? [Qt.LeftEdge, Qt.TopEdge, Qt.RightEdge, Qt.BottomEdge,
                    Qt.LeftEdge | Qt.TopEdge, Qt.RightEdge | Qt.TopEdge,
                    Qt.LeftEdge | Qt.BottomEdge, Qt.RightEdge | Qt.BottomEdge] : []
                delegate: Item {
                    id: grip
                    required property int modelData
                    readonly property bool horizontal: !!(modelData & (Qt.LeftEdge | Qt.RightEdge))
                    readonly property bool vertical: !!(modelData & (Qt.TopEdge | Qt.BottomEdge))
                    readonly property bool corner: horizontal && vertical
                    objectName: "resize-edge-" + modelData
                    width: horizontal ? (corner ? 34 : 32) : 68
                    height: vertical ? (corner ? 34 : 30) : 58
                    function offsetX(w) { return !horizontal ? (w - width) / 2 : modelData & Qt.LeftEdge ? 0 : w - width }
                    function offsetY(h) { return !vertical ? (h - height) / 2 : modelData & Qt.TopEdge ? 0 : h - height }
                    x: offsetX(parent.width)
                    y: offsetY(parent.height)
                    Rectangle {
                        anchors.centerIn: parent
                        anchors.horizontalCenterOffset: !grip.horizontal ? 0 : grip.modelData & Qt.LeftEdge ? -6 : 6
                        anchors.verticalCenterOffset: !grip.vertical ? 0 : grip.modelData & Qt.TopEdge ? -6 : 6
                        width: grip.corner ? 14 : grip.horizontal ? 6 : 40
                        height: grip.corner ? 14 : grip.vertical ? 6 : 32
                        radius: 7
                        color: frame.palette.highlight
                        border.color: frame.palette.window
                    }
                    // Moving the window origin rebases Wayland pointer events.
                    // Hold just the leading grips still until release. The frame,
                    // label and keys stay on the live keyboard surface.
                    Loader {
                        id: input
                        active: Qt.platform.pluginName.startsWith("wayland")
                            && !!(grip.modelData & (Qt.LeftEdge | Qt.TopEdge))
                        sourceComponent: InputHandle {
                            id: hit
                            visible: floating.visible && floating.resizing
                            width: grip.width
                            height: grip.height
                            readonly property rect area: floating.gripBounds
                            LayerShell.Window.scope: "uke-resize-grip"
                            LayerShell.Window.margins: floating.nativePanel.floatingMargins(
                                area.x + grip.offsetX(area.width), area.y + grip.offsetY(area.height))
                            onAreaChanged: if (visible) Qt.callLater(commit)
                            function commit() {
                                if (visible)
                                    floating.nativePanel.commitFloatingPosition(hit)
                            }
                        }
                    }
                    Item {
                        parent: input.item?.contentItem ?? grip
                        anchors.fill: parent
                        HoverHandler {
                            cursorShape: !grip.corner ? (grip.horizontal ? Qt.SizeHorCursor : Qt.SizeVerCursor)
                                : !!(grip.modelData & Qt.LeftEdge) === !!(grip.modelData & Qt.TopEdge)
                                    ? Qt.SizeFDiagCursor : Qt.SizeBDiagCursor
                        }
                        PanelDrag {
                            dragThreshold: 3
                            onActiveChanged: {
                                if (active && !floating.activeEdges) {
                                    floating.resizeStart = floating.draft
                                    floating.activeEdges = grip.modelData
                                } else if (!active && floating.activeEdges === grip.modelData) {
                                    floating.activeEdges = 0
                                }
                            }
                            onDisplaced: (dx, dy) => {
                                if (floating.resizing && floating.activeEdges === grip.modelData)
                                    floating.resizeFrom(floating.resizeStart, grip.modelData, dx, dy)
                            }
                        }
                    }
                }
            }
        }
    }

    MultiPointTouchArea {
        anchors.fill: parent
        visible: floating.dismissing
        mouseEnabled: true
    }
}
