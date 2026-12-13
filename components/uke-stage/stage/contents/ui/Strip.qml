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
    property real ukeStageX: 0
    property real ukeStageY: 0
    property real ukeStageWidth: 0
    property real ukeStageHeight: 0
    // The two effects run in separate JS engines. Only pass primitive values.
    property string ukeStageLayouts: ""
    readonly property int ukeStageDuration: controller.transitionMs
    readonly property int motionTime: Kirigami.Units.longDuration > 0 ? ukeStageDuration : 0
    readonly property int cardWidth: Math.min(Math.max(72, Math.floor(area.width / 4)),
        Math.round(Math.max(86, Math.min(164, area.width * 0.075)) * controller.previewScale / 100))
    readonly property int cardHeight: Math.max(108, Math.round(cardWidth * 0.88))
    readonly property int pitch: cardHeight + controller.spacing
    readonly property int footer: controller.groupButton && foreground.length > 1 ? 56 : 0
    readonly property int capacity: Math.max(1, Math.min(controller.maxGroups, Math.floor((area.height - footer) / pitch)))
    readonly property int count: Math.min(capacity, groups.length)
    readonly property int start: Math.min(offset, Math.max(0, groups.length - count))
    readonly property int contentHeight: count * pitch + footer
    readonly property int contentTop: Math.round((height - contentHeight) / 2)
    readonly property bool blocked: controller.popups.some(w => w && !w.deleted && !w.hidden && !w.minimized &&
        (w.onAllDesktops || !w.desktops.length || w.desktops.includes(WM.Workspace.currentDesktopForScreen(output))) &&
        (!w.activities.length || w.activities.includes(WM.Workspace.currentActivity)) &&
        w.x < x + cardWidth + 6 && w.x + w.width > x && w.y < y + contentTop + contentHeight &&
        w.y + w.height > y + contentTop)
    readonly property bool movingHere: !!controller.movingWindow && controller.movingWindow.output === output &&
        WM.Workspace.cursorPos.x >= x && WM.Workspace.cursorPos.x <= x + cardWidth + 60
    readonly property var dropTarget: movingHere ? cardAt(WM.Workspace.cursorPos) : null
    readonly property bool covered: foreground.some(w => w && !w.deleted &&
        (w.fullScreen || (w.x < area.x + cardWidth + 8 && w.y < y + contentTop + contentHeight &&
                         w.y + w.height > y + contentTop)))
    readonly property bool fullscreen: foreground.some(w => w && !w.deleted && w.fullScreen)
    readonly property bool available: count > 0 || footer > 0
    readonly property bool wanted: controller.running && available && !fullscreen && !blocked &&
        (movingHere || dragging || revealed || (controller.recent && !covered))

    flags: Qt.BypassWindowManagerHint | Qt.FramelessWindowHint | Qt.WindowDoesNotAcceptFocus
    title: "Uke Stage"
    color: "transparent"
    width: cardWidth + 32
    // A stable surface lets remaining cards cross the old strip bounds during reflow.
    height: Math.max(1, Math.min(area.height, controller.maxGroups * pitch + 56))
    x: Math.round(area.x)
    y: Math.round(area.y + (area.height - height) / 2)
    visible: wanted || shelf.opacity > 0
    function updateMask() {
        if (stateModel) stateModel.mask(strip, wanted ? count : 0, pitch, cardWidth + 5,
                                        wanted ? footer : 0, contentTop, controller.spacing)
    }
    function queueLayout() {
        Qt.callLater(strip.updateMask)
        Qt.callLater(strip.syncCards)
    }
    onGroupsChanged: queueLayout()
    onStartChanged: queueLayout()
    onContentTopChanged: queueLayout()
    onFooterChanged: queueLayout()
    onCountChanged: queueLayout()
    onPitchChanged: queueLayout()
    onCardWidthChanged: queueLayout()
    onVisibleChanged: queueLayout()
    onWantedChanged: queueLayout()
    onBlockedChanged: if (blocked) revealed = false
    Component.onCompleted: queueLayout()
    function cardAt(point) {
        // Leave the physical screen border and all inter-card gaps to KWin.
        const dx = point.x - x
        if (blocked || !visible || fullscreen || dx < 16 || dx >= cardWidth + 3) return null
        for (let i = 0; i < cards.count; ++i) {
            const card = cards.itemAt(i)
            if (!card || !card.present) continue
            const dy = point.y - y - card.y
            if (dy >= 4 && dy < cardHeight - 4) return card.members[0]
        }
        return null
    }
    function overDetach(point) {
        return visible && !blocked && !fullscreen && footer > 0 && point.x >= x + 16 &&
            point.x < x + cardWidth + 3 && point.y >= y + parkGroup.y &&
            point.y < y + parkGroup.y + parkGroup.height
    }
    function syncCards() {
        // Keep each surviving thumbnail attached to its window across row changes.
        if (!controller || !controller.running || !cards) return
        const rows = visible ? groups.slice(start, start + count) : []
        const pool = []
        for (let i = 0; i < cards.count; ++i) {
            const card = cards.itemAt(i)
            if (card && typeof card.showRow === "function") pool.push(card)
        }
        const matches = rows.map(row => {
            const index = pool.findIndex(c => c.members.some(w => w && row.includes(w)))
            return index < 0 ? null : pool.splice(index, 1)[0]
        })
        for (let i = 0; i < rows.length; ++i) {
            let card = matches[i]
            if (!card) {
                const free = pool.findIndex(c => !c.members.length)
                const retired = pool.findIndex(c => !c.present)
                card = pool.splice(free >= 0 ? free : Math.max(0, retired), 1)[0]
            }
            if (card) card.showRow(i, rows[i])
        }
        for (const card of pool) card.retire()
    }
    function scrollBy(amount) {
        offset = Math.max(0, Math.min(groups.length - count, start + amount))
        if (touchTimeout.running) touchTimeout.restart()
    }
    function setDestination(rows, w, previousStart = start, top = contentTop) {
        const index = rows.findIndex(row => row.includes(w))
        const row = rows[index] || []
        const layer = Math.max(0, Math.min(2, row.indexOf(w)))
        const slot = Math.max(0, Math.min(capacity - 1, index - previousStart))
        ukeStageWidth = cardWidth * (row.length > 1 ? 0.81 : 0.94)
        ukeStageHeight = cardHeight * 0.74
        ukeStageX = x + 8 + layer * cardWidth * 0.075 + ukeStageWidth / 2
        ukeStageY = y + top + slot * pitch + cardHeight * (0.49 - layer * 0.042)
        ukeStageFlight = index >= 0
    }
    function centerWindow(w) {
        if (!w.moveable || w.move || w.resize || w.fullScreen || w.maximizeMode || w.tile ||
            w.width >= area.width || w.height >= area.height) return
        const margin = controller.recent && area.width - w.width > cardWidth + 30 ? cardWidth + 10 : 0
        const left = Math.max(margin, (area.width - w.width + margin * 0.55) / 2)
        stateModel.center(w, Qt.rect(Math.round(area.x + left), Math.round(area.y + (area.height - w.height) / 2),
                                     w.width, w.height))
    }
    function arrange(front, oldFront) {
        // Keep the previous group on the left. Only an explicit + reflows it.
        const previous = oldFront.filter(w => front.includes(w))
        const windows = previous.concat(front.filter(w => !previous.includes(w)))
        const columns = Math.ceil(Math.sqrt(windows.length))
        const rows = Math.ceil(windows.length / columns)
        const gap = 8
        const inset = controller.recent && (count || controller.groupButton) && area.width > cardWidth + columns * 360
            ? cardWidth + 10 : 0
        const span = area.width - inset - gap
        ukeStageLayouts = "|" + windows.map(w => [w.x, w.y, w.width, w.height].join(",")).join("|") + "|"
        layoutTimeout.restart()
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
    Timer {
        id: layoutTimeout
        interval: Math.max(200, strip.motionTime)
        onTriggered: strip.ukeStageLayouts = ""
    }
    function revealByTouch() {
        revealed = true
        touchTimeout.restart()
    }
    Timer {
        id: touchTimeout
        interval: 5000
        onTriggered: {
            if (strip.dragging) restart()
            else strip.revealed = false
        }
    }
    onRevealedChanged: if (!revealed) touchTimeout.stop()
    Connections {
        target: WM.Workspace
        enabled: strip.controller.running && strip.available && !strip.fullscreen &&
            (!strip.controller.recent || strip.covered || strip.revealed)
        function onCursorPosChanged() {
            if (touchTimeout.running) return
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
            enabled: strip.footer > 0
            opacity: enabled ? 1 : 0
            Behavior on opacity { NumberAnimation { duration: strip.motionTime } }
            x: 3
            y: strip.contentTop + strip.count * strip.pitch + 4
            Behavior on y { NumberAnimation { duration: strip.motionTime; easing.type: Easing.InOutCubic } }
            width: strip.cardWidth
            height: 48
            radius: height / 2
            readonly property bool hot: parkHit.containsMouse || parkHit.pressed ||
                (strip.movingHere && strip.overDetach(WM.Workspace.cursorPos))
            color: hot ? Kirigami.Theme.highlightColor : "#e6242931"
            Behavior on color { ColorAnimation { duration: strip.motionTime / 3 } }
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
                readonly property bool turkish: Qt.locale().name.startsWith("tr")
                text: strip.movingHere ? (turkish ? "Ayır" : "Detach") : (turkish ? "Kenara al" : "Set aside")
                color: parkGroup.hot ? Kirigami.Theme.highlightedTextColor : "white"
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
            id: cards
            // At most eight visible and eight outgoing cards. Only populated slots render.
            model: 16
            delegate: Item {
                id: card
                required property int index
                property var members: []
                property int slot: 0
                property bool present: false
                readonly property bool highlight: !!strip.dropTarget && members.includes(strip.dropTarget)
                function showRow(nextSlot, row) {
                    release.stop()
                    if (members.length !== row.length || members.some((w, i) => w !== row[i]))
                        members = row
                    slot = nextSlot
                    present = true
                }
                function retire() {
                    if (!strip.visible) {
                        release.stop()
                        members = []
                    } else if (present) release.restart()
                    present = false
                }
                Timer {
                    id: release
                    interval: strip.motionTime
                    onTriggered: if (!card.present) card.members = []
                }
                visible: members.length > 0
                enabled: present
                opacity: present ? 1 : 0
                scale: present ? 1 : 0.80
                Behavior on opacity {
                    NumberAnimation { duration: strip.motionTime; easing.type: card.present ? Easing.InCubic : Easing.OutCubic }
                }
                Behavior on scale { NumberAnimation { duration: strip.motionTime; easing.type: Easing.OutCubic } }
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
                y: strip.contentTop + slot * strip.pitch
                Behavior on y {
                    enabled: card.present
                    NumberAnimation { duration: strip.motionTime; easing.type: Easing.InOutCubic }
                }
                z: hot ? 2 : 1
                width: strip.cardWidth
                height: strip.cardHeight

                Rectangle {
                    anchors.fill: parent
                    anchors.margins: 2
                    radius: 10
                    color: Qt.alpha(Kirigami.Theme.highlightColor, 0.26)
                    border.width: 2
                    border.color: Kirigami.Theme.highlightColor
                    opacity: card.highlight ? 1 : 0
                    Behavior on opacity { NumberAnimation { duration: strip.motionTime / 3 } }
                }

                Item {
                    id: pile
                    anchors.fill: parent
                    scale: card.highlight ? 0.88 : card.hot || pair.containsMouse ? 1.06 : 1
                    transformOrigin: Item.Left
                    Behavior on scale { NumberAnimation { duration: strip.motionTime; easing.type: Easing.OutCubic } }
                    transform: Rotation {
                        origin.x: card.width * 0.5
                        origin.y: card.height * 0.5
                        axis.y: 1
                        axis.z: 0
                        angle: strip.controller.flat ? 0 : strip.controller.tilt
                        Behavior on angle { NumberAnimation { duration: strip.motionTime } }
                    }
                    Repeater {
                        model: strip.visible ? card.depth : 0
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
                            x: strip.x + card.x + hit.mouseX - width / 2
                            y: strip.y + card.y + hit.mouseY - height / 2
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
                        const accept = dragged ? canDrop(mouse) : hit.contains(Qt.point(mouse.x, mouse.y))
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
                    width: 48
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
