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
    readonly property int ukeStageDuration: controller.transitionMs
    readonly property int motionTime: Math.round(Math.min(ukeStageDuration * 0.55, Kirigami.Units.longDuration))
    readonly property int cardWidth: Math.min(Math.max(72, Math.floor(area.width / 4)),
        Math.round(Math.max(86, Math.min(164, area.width * 0.075)) * controller.previewScale / 100))
    readonly property int pitch: Math.max(74, Math.round(cardWidth * 0.94))
    readonly property int footer: controller.groupButton && foreground.length > 1 ? 44 : 0
    readonly property int capacity: Math.max(1, Math.min(controller.maxGroups, Math.floor((area.height - footer) / pitch)))
    readonly property int count: Math.min(capacity, groups.length)
    readonly property int start: Math.min(offset, Math.max(0, groups.length - count))
    readonly property bool covered: foreground.some(w => w && !w.deleted &&
        (w.fullScreen || (w.x < area.x + cardWidth + 8 && w.y < y + height && w.y + w.height > y)))
    readonly property bool fullscreen: foreground.some(w => w && !w.deleted && w.fullScreen)
    readonly property bool available: count > 0 || footer > 0
    readonly property bool wanted: controller.running && available && !fullscreen &&
        (dragging || revealed || (controller.recent && !covered))

    flags: Qt.BypassWindowManagerHint | Qt.FramelessWindowHint | Qt.WindowDoesNotAcceptFocus
    title: "Uke Stage"
    color: "transparent"
    width: cardWidth + 32
    height: Math.max(1, count * pitch + footer)
    x: Math.round(area.x)
    y: Math.round(area.y + (area.height - height) / 2)
    visible: wanted || shelf.opacity > 0
    function updateMask() { stateModel.mask(strip, count, pitch, cardWidth + 5, footer) }
    onFooterChanged: if (stateModel) updateMask()
    onCountChanged: if (stateModel) updateMask()
    onPitchChanged: if (stateModel) updateMask()
    onCardWidthChanged: if (stateModel) updateMask()
    onVisibleChanged: if (visible) updateMask()
    function scrollBy(amount) {
        offset = Math.max(0, Math.min(groups.length - count, start + amount))
    }
    function setDestination(rows, w, previousStart = start) {
        const index = rows.findIndex(row => row.includes(w))
        ukeStageY = area.y + area.height / 2 +
            (Math.max(0, Math.min(capacity - 1, index - previousStart)) + 0.5 - Math.min(capacity, rows.length) / 2) * pitch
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
    function arrange(front) {
        // Keep the previous group on the left. Only an explicit + reflows it.
        const previous = foreground.filter(w => front.includes(w))
        const windows = previous.concat(front.filter(w => !previous.includes(w)))
        const columns = Math.ceil(Math.sqrt(windows.length))
        const rows = Math.ceil(windows.length / columns)
        const gap = 8
        const inset = controller.recent && (count || controller.groupButton) && area.width > cardWidth + columns * 360
            ? cardWidth + 10 : 0
        const span = area.width - inset - gap
        for (let i = 0; i < windows.length; ++i) {
            const w = windows[i]
            if (!w || w.deleted || w.fullScreen || w.move || w.resize) continue
            const row = Math.floor(i / columns)
            const col = i % columns
            const across = Math.min(columns, windows.length - row * columns)
            const x = area.x + inset + gap + Math.floor(col * span / across)
            const y = area.y + gap + Math.floor(row * (area.height - gap) / rows)
            const width = Math.max(1, Math.floor(span / across) - gap)
            const height = Math.max(1, Math.floor((area.height - gap) / rows) - gap)
            if (w.tile) w.tile = null
            if (w.maximizeMode) w.setMaximize(false, false)
            if (w.resizeable) w.frameGeometry = Qt.rect(x, y, width, height)
            else if (w.moveable) w.frameGeometry = Qt.rect(x + Math.max(0, (width - w.width) / 2),
                y + Math.max(0, (height - w.height) / 2), w.width, w.height)
            stateModel.firstPlacement(w)
        }
    }
    Connections {
        target: WM.Workspace
        enabled: strip.controller.running && strip.available && !strip.fullscreen &&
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
            Behavior on x { NumberAnimation { duration: strip.motionTime; easing.type: Easing.OutCubic } }
        }
        Behavior on opacity { NumberAnimation { duration: strip.motionTime } }
        Rectangle {
            id: parkGroup
            visible: strip.footer > 0
            x: 3
            y: strip.count * strip.pitch + 4
            width: strip.cardWidth
            height: 36
            radius: height / 2
            color: parkHit.containsMouse || parkHit.pressed ? Kirigami.Theme.highlightColor : "#e6242931"
            border.color: "#66ffffff"
            Accessible.role: Accessible.Button
            Accessible.name: parkLabel.text
            Accessible.onPressAction: parkGroup.park()
            function park() {
                if (strip.foreground.length < 2) return
                strip.revealed = false
                strip.controller.request(strip.controller.desktop, strip.foreground[0])
            }
            Text {
                id: parkLabel
                anchors.centerIn: parent
                horizontalAlignment: Text.AlignHCenter
                width: parent.width - 10
                fontSizeMode: Text.HorizontalFit
                minimumPixelSize: 9
                text: Qt.locale().name.startsWith("tr") ? "Kenara al" : "Set aside"
                color: parkHit.containsMouse || parkHit.pressed ? Kirigami.Theme.highlightedTextColor : "white"
            }
            MouseArea {
                id: parkHit
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: parkGroup.park()
            }
        }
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
                x: 3
                y: index * strip.pitch
                z: hot ? 2 : 1
                width: strip.cardWidth
                height: strip.pitch

                Item {
                    id: pile
                    anchors.fill: parent
                    scale: card.hot || pair.containsMouse ? 1.10 : 1
                    transformOrigin: Item.Left
                    Behavior on scale { NumberAnimation { duration: strip.motionTime; easing.type: Easing.OutCubic } }
                    transform: [
                        Rotation {
                            origin.x: card.width * 0.5
                            origin.y: card.height * 0.5
                            axis.y: 1
                            axis.z: 0
                            angle: strip.controller.flat || card.hot ? 0 : 28
                            Behavior on angle { NumberAnimation { duration: strip.motionTime } }
                        },
                        Rotation {
                            origin.x: card.width / 2
                            origin.y: card.height / 2
                            angle: strip.controller.flat || card.hot ? 0 : (strip.count / 2 - card.index - 0.5) * 3.8
                            Behavior on angle { NumberAnimation { duration: strip.motionTime } }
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
                    id: badges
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
                Rectangle {
                    visible: card.members.length > 1
                    anchors.left: parent.left
                    anchors.top: parent.top
                    anchors.topMargin: 5
                    width: countLabel.implicitWidth + 12
                    height: countLabel.implicitHeight + 4
                    radius: height / 2
                    color: Kirigami.Theme.highlightColor
                    Text {
                        id: countLabel
                        anchors.centerIn: parent
                        text: card.members.length
                        color: Kirigami.Theme.highlightedTextColor
                        font: Kirigami.Theme.smallFont
                    }
                }
                MouseArea {
                    id: hit
                    anchors.fill: parent
                    hoverEnabled: true
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    cursorShape: pressed ? Qt.ClosedHandCursor : Qt.PointingHandCursor
                    property real originX
                    property real originY
                    property var chosen
                    property bool pulled: false
                    property bool joining: false
                    property bool scrolling: false
                    function canDrop(mouse) {
                        const point = hit.mapToItem(shelf, mouse.x, mouse.y)
                        const gy = point.y + strip.y
                        return point.x > strip.cardWidth + 5 && point.x < strip.area.width &&
                               gy >= strip.area.y && gy < strip.area.y + strip.area.height
                    }
                    function finish() {
                        pulled = false
                        scrolling = false
                        joining = false
                        chosen = null
                        strip.dragging = false
                    }
                    Component.onDestruction: if (pressed) finish()
                    Loader {
                        active: hit.pressed && hit.pulled && !!hit.chosen
                        sourceComponent: Window {
                            flags: Qt.BypassWindowManagerHint | Qt.FramelessWindowHint |
                                   Qt.WindowTransparentForInput | Qt.WindowDoesNotAcceptFocus
                            color: "transparent"
                            visible: true
                            width: Math.max(165, strip.cardWidth * 1.6)
                            height: strip.pitch * 1.55 + 35
                            x: WM.Workspace.cursorPos.x - width / 2
                            y: WM.Workspace.cursorPos.y - height / 2
                            WM.WindowThumbnail {
                                anchors.fill: parent
                                anchors.bottomMargin: 35
                                client: hit.chosen || null
                                opacity: hit.joining ? 0.92 : 0.55
                            }
                            Rectangle {
                                anchors.bottom: parent.bottom
                                anchors.horizontalCenter: parent.horizontalCenter
                                width: hint.implicitWidth + 22
                                height: hint.implicitHeight + 10
                                radius: height / 2
                                color: hit.joining ? Kirigami.Theme.highlightColor : Kirigami.Theme.backgroundColor
                                Text {
                                    id: hint
                                    anchors.centerIn: parent
                                    readonly property bool turkish: Qt.locale().name.startsWith("tr")
                                    text: !hit.joining ? (turkish ? "İptal" : "Cancel") :
                                        strip.foreground.length ? (turkish ? "+ Gruba ekle" : "+ Add to group") :
                                                                   (turkish ? "Aç" : "Open")
                                    color: hit.joining ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
                                }
                            }
                        }
                    }
                    onPressed: mouse => {
                        const badge = Math.floor((mouse.x - badges.x) / (card.iconSize + badges.spacing))
                        chosen = (mouse.y >= badges.y && mouse.y <= badges.y + badges.height &&
                                  badge >= 0 && badge < card.icons.length) ? card.icons[badge] : card.members[0]
                        originX = mouse.x
                        originY = mouse.y
                        strip.dragging = true
                    }
                    onPositionChanged: mouse => {
                        if (!pressed) return
                        const dx = mouse.x - originX
                        const dy = mouse.y - originY
                        if (!pulled && Math.abs(dy) > 22 && Math.abs(dy) > Math.abs(dx)) scrolling = true
                        if (!scrolling && dx > 20) pulled = true
                        joining = pulled && canDrop(mouse)
                    }
                    onCanceled: finish()
                    onReleased: mouse => {
                        const client = chosen
                        const scroll = scrolling
                        const dragged = pulled || mouse.x - originX > 20
                        const accept = dragged ? canDrop(mouse) : containsMouse
                        const add = dragged || mouse.button === Qt.RightButton || (mouse.modifiers & Qt.ShiftModifier)
                        finish()
                        if (scroll) {
                            strip.scrollBy(mouse.y > originY ? -1 : 1)
                            return
                        }
                        if (!client || client.deleted || !accept) return
                        strip.revealed = false
                        strip.controller.request(add ? strip.controller.join : strip.controller.select, client)
                    }
                    onWheel: wheel => {
                        if (wheel.angleDelta.y) strip.scrollBy(wheel.angleDelta.y > 0 ? -1 : 1)
                    }
                }
                MouseArea {
                    id: pair
                    anchors.top: parent.top
                    anchors.topMargin: 3
                    anchors.right: parent.right
                    width: Math.min(40, card.width * 0.45)
                    height: width
                    visible: strip.foreground.length > 0 && card.members.length > 0 && !strip.dragging
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    Accessible.role: Accessible.Button
                    Accessible.name: Qt.locale().name.startsWith("tr") ? "Gruba ekle ve yan yana aç" :
                                                                         "Add to group and arrange side by side"
                    function add() {
                        const w = card.members[0]
                        if (!w || w.deleted) return
                        strip.revealed = false
                        strip.controller.request(strip.controller.joinAndTile, w)
                    }
                    Accessible.onPressAction: add()
                    onClicked: add()
                    Rectangle {
                        anchors.centerIn: parent
                        width: Math.round(parent.width * (pair.pressed ? 0.62 : pair.containsMouse ? 0.82 : 0.70))
                        height: width
                        radius: width / 2
                        color: pair.containsMouse ? Kirigami.Theme.highlightColor : "#e6242931"
                        border.color: "#aaffffff"
                        Repeater {
                            model: 2
                            Rectangle {
                                required property int index
                                anchors.centerIn: parent
                                width: Math.round(parent.width / 2)
                                height: 2
                                rotation: index * 90
                                color: pair.containsMouse ? Kirigami.Theme.highlightedTextColor : "white"
                            }
                        }
                    }
                }
            }
        }
    }
}
