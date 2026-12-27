pragma ComponentBehavior: Bound

import QtCore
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
    signal surfaceClosed()

    readonly property int inset: 10
    readonly property var output: keyboardScreen ? nativePanel.floatingScreen() : null
    readonly property rect workArea: output ? output.availableGeometry : Qt.rect(0, 0, Screen.width, Screen.height)
    readonly property int widthLimit: Math.max(1, Math.min(780, workArea.width - 2 * inset))
    readonly property int heightLimit: Math.max(1, workArea.height - 2 * inset)
    readonly property int minimumPanelWidth: Math.min(desktop ? 500 : 300, widthLimit)
    readonly property int moveSpanX: Math.max(0, workArea.width - width - 2 * inset)
    readonly property int moveSpanY: Math.max(0, workArea.height - height - 2 * inset)
    property real horizontal: placement.horizontal
    property real vertical: placement.vertical
    property real widthFraction: placement.widthFraction
    property bool resizing: false
    property int resizeLeft: 0
    property int resizeTop: 0
    readonly property Placement placement: desktop ? desktopPlacement : compactPlacement
    readonly property DesktopDeck deck: deckLoader.item as DesktopDeck
    readonly property int marginLeft: inset + (resizing ? Math.min(moveSpanX, resizeLeft) : Math.round(moveSpanX * bounded(horizontal)))
    readonly property int marginTop: inset + (resizing ? Math.min(moveSpanY, resizeTop) : Math.round(moveSpanY * bounded(vertical)))

    function bounded(value) {
        return Math.max(0, Math.min(1, value))
    }

    title: desktop ? qsTr("Uke PC Keyboard and Touchpad") : qsTr("Uke Floating Keyboard")
    screen: keyboardScreen
    width: Math.max(minimumPanelWidth, Math.round(widthLimit * bounded(widthFraction)))
    height: Math.min(heightLimit, toolbar.height + Math.round(width * heightPercent / 100))
    transientParent: null
    flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowDoesNotAcceptFocus
    color: "transparent"

    BackgroundBlur {
        id: backdrop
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
    LayerShell.Window.margins: nativePanel.floatingMargins(marginLeft, marginTop)

    onClosing: surfaceClosed()
    onPlacementChanged: {
        if (placement) {
            horizontal = Qt.binding(() => floating.placement.horizontal)
            vertical = Qt.binding(() => floating.placement.vertical)
            widthFraction = Qt.binding(() => floating.placement.widthFraction)
        }
    }

    component Placement: Settings {
        property real horizontal: 0.5
        property real vertical: 0.82
        required property real widthFraction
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

    Controls.Control {
        id: frame
        anchors.fill: parent
        padding: 0
        focusPolicy: Qt.NoFocus

        background: Rectangle {
            radius: 8
            color: backdrop.active ? Qt.alpha(frame.palette.window, floating.blurOpacity) : frame.palette.window
            border.color: frame.palette.mid
        }

        contentItem: Item {
            RowLayout {
                id: toolbar
                z: 1
                height: 36
                width: parent.width
                spacing: 2

                Controls.ToolButton {
                    objectName: "move-floating-keyboard"
                    Layout.fillWidth: true
                    Layout.minimumWidth: 36
                    Layout.fillHeight: true
                    icon.name: "transform-move"
                    icon.source: "icons/drag.svg"
                    Accessible.name: qsTr("Drag to move keyboard")
                    focusPolicy: Qt.NoFocus

                    DragHandler {
                        target: null
                        onActiveChanged: {
                            if (!active) {
                                floating.placement.horizontal = floating.horizontal
                                floating.placement.vertical = floating.vertical
                            }
                        }
                        onActiveTranslationChanged: {
                            if (!active)
                                return
                            if (floating.moveSpanX > 0)
                                floating.horizontal = floating.bounded((floating.marginLeft - floating.inset + activeTranslation.x) / floating.moveSpanX)
                            if (floating.moveSpanY > 0)
                                floating.vertical = floating.bounded((floating.marginTop - floating.inset + activeTranslation.y) / floating.moveSpanY)
                        }
                    }
                }

                Controls.ToolButton {
                    objectName: "resize-floating-keyboard"
                    Layout.fillHeight: true
                    implicitWidth: 40
                    icon.name: "transform-scale"
                    icon.source: "icons/resize-width.svg"
                    Accessible.name: qsTr("Drag to resize keyboard")
                    focusPolicy: Qt.NoFocus

                    DragHandler {
                        target: null
                        property int startWidth
                        xAxis.enabled: true
                        yAxis.enabled: false
                        onActiveChanged: {
                            if (active) {
                                startWidth = floating.width
                                floating.resizeLeft = floating.marginLeft - floating.inset
                                floating.resizeTop = floating.marginTop - floating.inset
                                floating.resizing = true
                            } else if (floating.resizing) {
                                if (floating.moveSpanX > 0)
                                    floating.horizontal = floating.bounded(floating.resizeLeft / floating.moveSpanX)
                                if (floating.moveSpanY > 0)
                                    floating.vertical = floating.bounded(floating.resizeTop / floating.moveSpanY)
                                floating.resizing = false
                                floating.placement.widthFraction = floating.widthFraction
                                floating.placement.horizontal = floating.horizontal
                                floating.placement.vertical = floating.vertical
                            }
                        }
                        onActiveTranslationChanged: {
                            if (active)
                                floating.widthFraction = floating.bounded((startWidth + activeTranslation.x) / floating.widthLimit)
                        }
                    }
                }

                Controls.ToolButton {
                    Layout.fillHeight: true
                    visible: floating.desktop
                    icon.name: "configure"
                    icon.source: "icons/settings.svg"
                    Accessible.name: qsTr("PC keyboard settings")
                    focusPolicy: Qt.NoFocus
                    onClicked: floating.settingsRequested()
                }

                Controls.ToolButton {
                    objectName: "floating-options"
                    Layout.fillHeight: true
                    readonly property bool protectedLayout: floating.privateTyping && floating.desktop
                    icon.name: protectedLayout ? "object-locked" : "configure"
                    icon.source: protectedLayout ? "icons/private-typing.svg" : "icons/settings.svg"
                    Accessible.name: protectedLayout ? qsTr("Private typing · Keyboard options") : qsTr("Keyboard options")
                    Controls.ToolTip.text: Accessible.name
                    Controls.ToolTip.visible: protectedLayout && (hovered || down)
                    focusPolicy: Qt.NoFocus
                    onClicked: floating.optionsRequested(this)
                }
                Controls.ToolButton {
                    objectName: "dock-floating-keyboard"
                    Layout.fillHeight: true
                    icon.name: "input-keyboard-virtual"
                    icon.source: "icons/keyboard-dock.svg"
                    Accessible.name: qsTr("Dock keyboard")
                    focusPolicy: Qt.NoFocus
                    onClicked: floating.dockRequested()
                }
            }

            Item {
                id: keyboardArea
                clip: true
                anchors.top: toolbar.bottom
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom

                Loader {
                    id: deckLoader
                    anchors.fill: parent
                    active: floating.desktop
                    sourceComponent: DesktopDeck {
                        nativePanel: floating.nativePanel
                        keycaps: floating.keycaps
                        touchCorrection: floating.touchCorrection && !floating.privateTyping
                    }
                }
            }
        }
    }
}
