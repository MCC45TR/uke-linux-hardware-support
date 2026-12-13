// SPDX-License-Identifier: MIT
import QtQuick
import org.kde.kwin as WM
import org.kde.kirigami as Kirigami

Window {
    id: strip
    required property var controller
    required property var stateModel
    required property var output
    property rect area
    property var groups: []
    property var foreground: []
    property int offset: 0
    property bool revealed: false
    property bool dragging: false
    property bool ukeStageFlight: false
    property real ukeStageX: x + cardWidth / 2
    property real ukeStageY: 0
    readonly property int cardWidth: Math.max(86, Math.min(164, Math.round(area.width * 0.075)))
    readonly property int pitch: Math.max(74, Math.round(cardWidth * 0.94))
    readonly property int capacity: Math.max(1, Math.min(6, Math.floor(area.height / pitch)))
    readonly property int count: Math.min(capacity, groups.length)
    readonly property int start: Math.min(offset, Math.max(0, groups.length - count))
    readonly property bool covered: foreground.some(w => w && !w.deleted &&
        (w.fullScreen || (w.x < area.x + cardWidth + 8 && w.y < y + height && w.y + w.height > y)))
    readonly property bool fullscreen: foreground.some(w => w && !w.deleted && w.fullScreen)
    readonly property bool wanted: controller.running && count > 0 && !fullscreen &&
        (dragging || revealed || (controller.recent && !covered))

    flags: Qt.BypassWindowManagerHint | Qt.FramelessWindowHint | Qt.WindowDoesNotAcceptFocus
    title: "Uke Stage"
    color: "transparent"
    width: cardWidth + 32
    height: Math.max(1, count * pitch)
    x: Math.round(area.x)
    y: Math.round(area.y + (area.height - height) / 2)
    visible: wanted || shelf.opacity > 0
    function updateMask() { stateModel.mask(strip, count, pitch, cardWidth + 5) }
    onCountChanged: updateMask()
    onPitchChanged: updateMask()
    onVisibleChanged: if (visible) updateMask()
    function setDestination(rows, w) {
        const index = rows.findIndex(row => row.includes(w))
        ukeStageY = area.y + area.height / 2 +
            (Math.max(0, Math.min(capacity - 1, index - start)) + 0.5 - Math.min(capacity, rows.length) / 2) * pitch
        ukeStageFlight = true
    }
    function centerWindow(w) {
        if (!w.moveable || w.move || w.resize || w.fullScreen || w.maximizeMode || w.tile ||
            w.width >= area.width || w.height >= area.height) return
        const margin = controller.recent && area.width - w.width > cardWidth + 30 ? cardWidth + 10 : 0
        const left = Math.max(margin, (area.width - w.width + margin * 0.55) / 2)
        stateModel.center(w, Qt.rect(Math.round(area.x + left), Math.round(area.y + (area.height - w.height) / 2),
                                     w.width, w.height))
    }
    Connections {
        target: WM.Workspace
        enabled: strip.controller.running && strip.count > 0 && !strip.fullscreen &&
            (!strip.controller.recent || strip.covered || strip.revealed)
        function onCursorPosChanged() {
            const p = WM.Workspace.cursorPos
            if (p.y >= strip.area.y && p.y < strip.area.y + strip.area.height &&
                p.x >= strip.x && p.x <= strip.x + 2) strip.revealed = true
            if (p.x > strip.x + strip.width || p.x < strip.x ||
                p.y < strip.area.y || p.y >= strip.area.y + strip.area.height) strip.revealed = false
        }
    }

    Item {
        id: shelf
        anchors.fill: parent
        opacity: strip.wanted ? 1 : 0
        enabled: strip.wanted
        transform: Translate {
            x: strip.wanted ? 0 : -strip.width
            Behavior on x { NumberAnimation { duration: 190; easing.type: Easing.OutCubic } }
        }
        Behavior on opacity { NumberAnimation { duration: 155 } }
        Repeater {
            model: strip.visible ? strip.count : 0
            delegate: Item {
                id: card
                required property int index
                readonly property var members: strip.groups[strip.start + index] || []
                readonly property var icons: {
                    const seen = new Set()
                    return members.filter(w => {
                        if (!w || w.deleted) return false
                        const app = w.desktopFileName || w.resourceClass || w.internalId
                        if (seen.has(app)) return false
                        seen.add(app)
                        return true
                    }).slice(0, 4)
                }
                readonly property bool hot: hit.containsMouse || hit.pressed
                readonly property int depth: Math.min(3, members.length)
                readonly property int iconSize: Math.round(Math.min(width * 0.31, (width - 8) / Math.max(1, icons.length)))
                x: hot ? 9 : 3
                y: index * strip.pitch
                z: hot ? 2 : 1
                width: strip.cardWidth
                height: strip.pitch
                scale: hot ? 1.10 : 1
                transformOrigin: Item.Left
                Behavior on scale { NumberAnimation { duration: 165; easing.type: Easing.OutCubic } }
                Behavior on x { NumberAnimation { duration: 150; easing.type: Easing.OutCubic } }

                Item {
                    id: pile
                    anchors.fill: parent
                    transform: [
                        Rotation {
                            origin.x: card.width * 0.5
                            origin.y: card.height * 0.5
                            axis.y: 1
                            axis.z: 0
                            angle: card.hot ? 0 : 28
                            Behavior on angle { NumberAnimation { duration: 165 } }
                        },
                        Rotation {
                            origin.x: card.width / 2
                            origin.y: card.height / 2
                            angle: card.hot ? 0 : (strip.count / 2 - card.index - 0.5) * 3.8
                            Behavior on angle { NumberAnimation { duration: 165 } }
                        }
                    ]
                    Repeater {
                        model: card.depth
                        delegate: WM.WindowThumbnail {
                            required property int index
                            readonly property var sourceWindow: card.members[index]
                            client: sourceWindow && !sourceWindow.deleted ? sourceWindow : null
                            width: card.width * (card.depth > 1 ? 0.81 : 0.94)
                            height: card.height * 0.74
                            x: 5 + index * card.width * 0.075
                            y: card.height * 0.12 - index * card.height * 0.042
                            z: -index
                            opacity: 1 - index * 0.09
                        }
                    }
                }
                Row {
                    x: 3
                    y: card.height - height - 6
                    spacing: 2
                    Repeater {
                        model: card.icons
                        delegate: Kirigami.Icon {
                            required property var modelData
                            width: card.iconSize
                            height: width
                            source: modelData ? modelData.icon : "application-x-executable"
                        }
                    }
                }
                MouseArea {
                    id: hit
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: pressed ? Qt.ClosedHandCursor : Qt.PointingHandCursor
                    property real originX
                    property var chosen
                    property bool pulled: false
                    Loader {
                        active: hit.pressed && hit.pulled && !!hit.chosen
                        sourceComponent: Window {
                            flags: Qt.BypassWindowManagerHint | Qt.FramelessWindowHint |
                                   Qt.WindowTransparentForInput | Qt.WindowDoesNotAcceptFocus
                            color: "transparent"
                            visible: true
                            width: strip.cardWidth * 1.6
                            height: strip.pitch * 1.55
                            x: WM.Workspace.cursorPos.x - width / 2
                            y: WM.Workspace.cursorPos.y - height / 2
                            WM.WindowThumbnail {
                                anchors.fill: parent
                                client: hit.chosen || null
                                opacity: 0.85
                            }
                        }
                    }
                    onPressed: mouse => {
                        pulled = false
                        chosen = card.members[0]
                        originX = mouse.x
                        strip.dragging = true
                    }
                    onPositionChanged: mouse => {
                        if (pressed) pulled = mouse.x - originX > 30
                    }
                    onCanceled: strip.dragging = false
                    onReleased: mouse => {
                        strip.dragging = false
                        if (!chosen || chosen.deleted) return
                        const add = (mouse.modifiers & Qt.ShiftModifier) || mouse.x - originX > 30
                        if (!add && !containsMouse) return
                        strip.revealed = false
                        strip.controller.request(add ? strip.controller.join : strip.controller.select, chosen)
                    }
                    onWheel: wheel => {
                        strip.offset = Math.max(0, Math.min(strip.groups.length - strip.count,
                            strip.start + (wheel.angleDelta.y > 0 ? -1 : 1)))
                    }
                }
            }
        }
    }
}
