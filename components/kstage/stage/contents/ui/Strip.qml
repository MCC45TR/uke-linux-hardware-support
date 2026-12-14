// SPDX-License-Identifier: MIT
import QtQuick
import org.kde.kwin as WM
import org.kde.kirigami as Kirigami
import org.kde.kirigami.platform as Platform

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
    property bool disposing: false
    property bool dragging: false
    property bool touched: false
    property bool latchedTablet: false
    readonly property bool tablet: dragging ? latchedTablet : Platform.Settings.tabletMode || touched
    property string orderScope: ""
    property bool customOrder: false
    property var menuClient: null
    property bool menuCanCompare: false
    property bool menuCanSplit: false
    property real menuY: 0
    readonly property bool menuOpen: !!menuClient && !menuClient.deleted && menuClient.minimized
    property int dragFrom: -1
    property int dragTo: -1
    property real pointerY: 0
    property real wheelRemainder: 0
    property bool ukeStageFlight: false
    property int ukeStageMillis: 0
    property real ukeStageX: 0
    property real ukeStageY: 0
    property real ukeStageWidth: 0
    property real ukeStageHeight: 0
    // The two effects run in separate JS engines. Only pass primitive values.
    property string ukeStageLayouts: ""
    readonly property int ukeStageDuration: controller.effectiveDuration
    readonly property int ukeStageEasing: controller.motionCurve
    readonly property int motionTime: ukeStageMillis || ukeStageDuration
    onUkeStageDurationChanged: ukeStageMillis = 0
    readonly property int edge: controller.edge
    readonly property real alignment: controller.edgeAlignment / 2
    readonly property bool horizontal: edge >= 2
    readonly property bool farSide: edge === 1 || edge === 3
    readonly property int tiltDirection: edge === 1 || edge === 2 ? -1 : 1
    readonly property int length: Math.floor(horizontal ? area.width : area.height)
    readonly property int crossRoom: Math.floor(horizontal ? area.height : area.width)
    readonly property int preferredCardWidth: Math.min(Math.max(72, Math.floor(area.width / 4)),
        Math.round(Math.max(86, Math.min(164, area.width * 0.075)) * controller.previewScale / 100))
    readonly property int preferredCardHeight: Math.max(tablet ? 128 : 108, Math.round(preferredCardWidth * 0.88))
    readonly property bool comparing: controller.comparison?.screen === output
    readonly property bool showPark: comparing || (controller.groupButton && foreground.length > 1)
    readonly property bool showDetach: (!comparing && foreground.length > 1) ||
        controller.movingWindow?.output === output ||
        (controller.fileDrag.active && controller.fileDrag.panelTask &&
         filePoint.x >= area.x && filePoint.x < area.x + area.width &&
         filePoint.y >= area.y && filePoint.y < area.y + area.height)
    readonly property int footer: showPark || showDetach ?
        Math.min(horizontal ? (tablet ? 116 : 96) : (tablet ? 64 : 56) * (showPark && showDetach ? 2 : 1),
                 groups.length ? Math.floor(length / 3) : length) : 0
    readonly property int spacing: Math.min(Math.round(controller.spacing * preferredCardWidth / 120),
                                             Math.max(0, Math.floor((length - footer) / 6)))
    readonly property real fit: Math.max(0, Math.min(1,
        (length - footer - spacing) / (horizontal ? preferredCardWidth : preferredCardHeight),
        (crossRoom - 6) / (horizontal ? preferredCardHeight : preferredCardWidth)))
    readonly property int cardWidth: Math.max(1, Math.floor(preferredCardWidth * fit))
    readonly property int cardHeight: Math.max(1, Math.floor(preferredCardHeight * fit))
    readonly property int thickness: horizontal ? cardHeight : cardWidth
    // Reserve space only for groups in the viewport, never a screen-sized overlay.
    readonly property int extra: Math.min(Math.max(0, Math.floor(crossRoom * 0.6) - thickness),
        thickness * (Math.min(3, Math.max(1, ...groups.slice(start, start + count).map(row => row.length))) - 1))
    readonly property int crossSize: Math.max(1, Math.min(crossRoom, thickness + extra + 32))
    property var expanded: null
    onExpandedChanged: Qt.callLater(strip.updateMask)
    onCrossSizeChanged: Qt.callLater(strip.updateMask)
    readonly property int pitch: (horizontal ? cardWidth : cardHeight) + spacing
    readonly property var rowLayout: layoutRows(groups)
    readonly property real cardSpan: rowOffset(start + count) - rowOffset(start)
    function layoutRows(rows) {
        const baseline = pitch - spacing
        const minimum = Math.min(baseline, tablet ? 78 : 64)
        const layout = []
        let offset = 0
        for (const row of rows) {
            let leading = baseline
            let trailing = 0
            for (let i = 0; i < Math.min(3, row.length); ++i) {
                const rect = thumbnail(row[i], i, row.length)
                const start = along(rect.x, rect.y)
                leading = Math.min(leading, start)
                trailing = Math.max(trailing, start + along(rect.width, rect.height))
            }
            const span = Math.max(minimum, Math.min(baseline, Math.ceil(trailing - leading + 8)))
            const inset = Math.max(0, Math.min(baseline - span, Math.round((leading + trailing - span) / 2)))
            layout.push({ offset, span, inset })
            offset += span + spacing
        }
        layout.push({ offset, span: baseline, inset: 0 })
        return layout
    }
    function rowOffset(row, layout = rowLayout) {
        const slot = Math.max(0, Math.min(layout.length - 1, Math.floor(row)))
        return layout[slot].offset + (layout[slot + 1] ? (row - slot) * (layout[slot].span + spacing) : 0)
    }
    function rowAt(position) {
        const local = position - contentTop + rowOffset(start)
        for (let i = start; i < start + count - 1; ++i)
            if (local < rowOffset(i + 1)) return i
        return Math.max(start, start + count - 1)
    }
    function rowBox(row, cross, depth, margin = 0) {
        return cell(cross, contentTop + rowOffset(row) - rowOffset(start) + margin, depth,
                    Math.max(0, rowLayout[row].span - 2 * margin))
    }
    readonly property int crossStart: farSide ? crossSize - thickness - 3 : 3
    function along(px, py) { return horizontal ? px : py }
    function inward(px, py) {
        const cross = horizontal ? py : px
        return farSide ? crossSize - cross : cross
    }
    function cell(cross, position, depth, span) {
        const start = farSide ? crossSize - cross - depth : cross
        return horizontal ? Qt.rect(position, start, span, depth) : Qt.rect(start, position, depth, span)
    }
    function footerBox(detach) {
        const together = showPark && showDetach
        const span = horizontal || !together ? footer : Math.floor(footer / 2)
        const depth = horizontal && together ? Math.floor(thickness / 2) : thickness
        const position = contentTop + cardSpan
        const shift = together && !detach ? 1 : 0
        if (horizontal)
            return Qt.rect(position + 4, crossStart + shift * depth + 3, Math.max(0, span - 8), Math.max(0, depth - 6))
        return cell(3, position + shift * span + 4, thickness, Math.max(0, span - 8))
    }
    // A single screen-space homography makes the far edge of every card
    // converge toward the display's centre, regardless of strip alignment.
    readonly property real planeX: horizontal ? output.geometry.x + output.geometry.width / 2 - x : farSide ? width : 0
    readonly property real planeY: horizontal ? farSide ? height : 0 : output.geometry.y + output.geometry.height / 2 - y
    readonly property real focalLength: Math.max(1, (horizontal ? output.geometry.height : output.geometry.width) * 0.55)
    onPlaneXChanged: Qt.callLater(strip.updateMask)
    onPlaneYChanged: Qt.callLater(strip.updateMask)
    onFocalLengthChanged: Qt.callLater(strip.updateMask)
    function plane(scale, depth, cx, cy) {
        if (horizontal)
            return Qt.matrix4x4(1, cx * depth, 0, -cx * cy * depth,
                                0, scale + cy * depth, 0, cy * (1 - scale - cy * depth),
                                0, 0, 1, 0,
                                0, depth, 0, 1 - cy * depth)
        return Qt.matrix4x4(scale + cx * depth, 0, 0, cx * (1 - scale - cx * depth),
                            cy * depth, 1, 0, -cy * cx * depth,
                            0, 0, 1, 0,
                            depth, 0, 0, 1 - cx * depth)
    }
    function projectPoint(px, py) {
        const dx = px - planeX
        const dy = py - planeY
        const denominator = 1 + sharedPlane.planeDepth * (horizontal ? dy : dx)
        return Qt.point(planeX + dx * (horizontal ? 1 : sharedPlane.planeScale) / denominator,
                        planeY + dy * (horizontal ? sharedPlane.planeScale : 1) / denominator)
    }
    function intersects(w) {
        const box = cell(0, contentTop, thickness + 8, contentHeight)
        return w.x < x + box.x + box.width && w.x + w.width > x + box.x &&
               w.y < y + box.y + box.height && w.y + w.height > y + box.y
    }
    readonly property int capacity: fit > 0 ? Math.min(controller.maxGroups, Math.floor((length - footer) / pitch)) : 0
    readonly property int count: Math.min(capacity, groups.length)
    readonly property int start: Math.min(offset, Math.max(0, groups.length - count))
    property bool panning: false
    property real fingerRow: 0
    property real viewRow: panning ? fingerRow : start
    Behavior on viewRow {
        enabled: !strip.panning
        NumberAnimation { id: coast; duration: strip.motionTime * 0.68; easing.type: strip.ukeStageEasing }
    }
    readonly property bool scrollingRows: panning || coast.running
    readonly property int firstRow: Math.floor(viewRow)
    readonly property int lastRow: Math.ceil(viewRow) + count
    onFirstRowChanged: queueLayout()
    onLastRowChanged: queueLayout()
    onScrollingRowsChanged: queueLayout()
    readonly property int contentHeight: cardSpan + footer
    readonly property int contentTop: Math.round(Math.max(0, surfaceLength - contentHeight) * alignment)
    readonly property bool blocked: controller.popups.some(w => w && !w.deleted && !w.hidden && !w.minimized &&
        (w.onAllDesktops || !w.desktops.length || w.desktops.includes(WM.Workspace.currentDesktopForScreen(output))) &&
        (!w.activities.length || w.activities.includes(WM.Workspace.currentActivity)) &&
        intersects(w))
    readonly property bool canDropWindow: controller.running && !controller.locked && controller.includesScreen(output) &&
        !!controller.movingWindow && !controller.movingWindow.fullScreen &&
        controller.movingWindow.output === output && !blocked && !fullscreen
    readonly property bool movingHere: canDropWindow &&
        inward(controller.movePoint.x - x, controller.movePoint.y - y) >= 0 &&
        inward(controller.movePoint.x - x, controller.movePoint.y - y) <= thickness + 60
    readonly property var dropTarget: movingHere && !overNewStage(controller.movePoint) ?
        cardAt(controller.movePoint) : null
    readonly property bool showExternalDrop: controller.running && !controller.locked &&
        controller.includesScreen(output) && !blocked && !fullscreen && controller.fileDrag.active &&
        (controller.fileDrag.panelTask || controller.openTextDrops) &&
        output.geometry.x <= filePoint.x && filePoint.x < output.geometry.x + output.geometry.width &&
        output.geometry.y <= filePoint.y && filePoint.y < output.geometry.y + output.geometry.height
    onShowExternalDropChanged: Qt.callLater(controller.offerDrop)
    function externalTargets() {
        const origin = output.geometry
        const zones = []
        if (newStage.visible)
            zones.push({ target: "", x: newStage.x - origin.x, y: newStage.y - origin.y,
                w: newStage.width, h: newStage.height })
        if (showDetach && wanted) {
            const box = detachWindow.box
            zones.push({ target: "", x: x + box.x - origin.x, y: y + box.y - origin.y,
                w: box.width, h: box.height })
        }
        if (!controller.fileDrag.panelTask || !wanted || scrollingRows || menuOpen) return zones
        for (let i = 0; i < count; ++i) {
            const w = groups[start + i]?.[0]
            if (!w || w.deleted) continue
            const rect = viewport.mapToItem(shelf, rowBox(start + i, 16, thickness - 13, 4))
            zones.push({ target: String(w.internalId), x: x + rect.x - origin.x, y: y + rect.y - origin.y,
                w: rect.width, h: rect.height })
        }
        return zones
    }
    function overNewStage(point) {
        return newStage.visible && point.x >= newStage.x && point.x < newStage.x + newStage.width &&
            point.y >= newStage.y && point.y < newStage.y + newStage.height
    }
    Window {
        id: newStage
        transientParent: null
        title: "KStage"
        flags: Qt.BypassWindowManagerHint | Qt.FramelessWindowHint |
               Qt.WindowTransparentForInput | Qt.WindowDoesNotAcceptFocus
        color: "transparent"
        visible: strip.showExternalDrop && !strip.controller.fileDrag.panelTask &&
            strip.area.width > 0 && strip.area.height > 0
        width: Math.max(1, Math.min(232, strip.area.width - 32))
        height: strip.tablet ? 56 : 46
        x: Math.round(strip.area.x + (strip.area.width - width) / 2)
        // Keep a top-mounted strip's cards reachable and leave KWin's edge free.
        y: strip.area.y + 16 + (strip.edge === 2 && strip.available ? strip.thickness : 0)
        Rectangle {
            anchors.fill: parent
            readonly property bool hot: strip.overNewStage(strip.showExternalDrop ? strip.filePoint : strip.controller.movePoint)
            radius: 12
            color: hot ? Kirigami.Theme.highlightColor : Kirigami.Theme.backgroundColor
            border.width: hot ? 2 : 1
            border.color: Kirigami.Theme.highlightColor
            Behavior on color {
                ColorAnimation { duration: strip.motionTime / 2; easing.type: strip.ukeStageEasing }
            }
            Text {
                anchors.fill: parent
                anchors.margins: 8
                horizontalAlignment: Text.AlignHCenter
                verticalAlignment: Text.AlignVCenter
                elide: Text.ElideRight
                readonly property bool turkish: Qt.locale().name.startsWith("tr")
                text: turkish ? ".txt dosyasını aç" : "Open .txt file"
                color: parent.hot ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
                font: Kirigami.Theme.defaultFont
            }
        }
    }
    readonly property point filePoint: controller.fileDrag.position
    readonly property bool fileNear: controller.fileDrag.active &&
        filePoint.x >= area.x && filePoint.x < area.x + area.width &&
        filePoint.y >= area.y && filePoint.y < area.y + area.height &&
        inward(filePoint.x - x, filePoint.y - y) <= thickness + 18
    property bool fileStageOpened: false
    onFileNearChanged: {
        if (!fileNear) fileStageOpened = false
        if (controller.fileDrag.active) Qt.callLater(controller.offerDrop)
    }
    readonly property var fileTarget: fileNear && !fileStageOpened ? cardAt(filePoint) : null
    onFileTargetChanged: {
        if (!controller.fileDrag.panelTask) {
            fileDwell.stop()
            if (fileTarget) fileDwell.start()
        }
        if (controller.fileDrag.active) Qt.callLater(controller.offerDrop)
    }
    Timer {
        id: fileDwell
        interval: 520
        onTriggered: {
            const target = strip.fileTarget
            if (!target || target.deleted || !strip.stateModel.owned(target)) return
            // Reflow puts a different card in the same slot. Require a fresh
            // pass at the edge before opening a second Stage.
            strip.fileStageOpened = true
            strip.controller.openFileStage(strip, target)
        }
    }
    property real pointerX: 0
    property var dragHandle: null
    readonly property var mergeTarget: {
        if (!wanted || !visible || scrollingRows || menuOpen) return null
        if (!dragHandle || !dragHandle.pressed || !lifted || dragTo < 0 || dragTo === dragFrom ||
            pointerX < 16 || pointerX >= thickness + 3 || dragTo >= groups.length) return null
        // Use the original slot, not a neighbour animated aside for sorting.
        const local = dragRowPosition(pointerY) - contentTop - rowOffset(dragTo) + rowOffset(start)
        if (local < 4 || local >= rowLayout[dragTo].span - 4) return null
        const row = groups[dragTo]
        return row.includes(lifted) ? null : row[0]
    }
    property real mergeProgress: 0
    onMergeTargetChanged: {
        dwell.stop()
        mergeProgress = 0
        if (mergeTarget) dwell.start()
    }
    NumberAnimation {
        id: dwell
        target: strip
        property: "mergeProgress"
        from: 0
        to: 1
        duration: 600
        onFinished: {
            if (strip.mergePreview(strip.lifted, strip.mergeTarget)) strip.dragHandle.finish()
        }
    }
    function mergePreview(source, target) {
        if (!source || source.deleted || !target || target.deleted ||
            !stateModel.owned(source) || !stateModel.owned(target) ||
            !groups.some(row => row.includes(source)) || !groups.some(row => row.includes(target))) return false
        dropLift(true, -1)
        revealed = false
        controller.request(controller.dropWindow, target, source)
        return true
    }
    readonly property bool covered: foreground.some(w => w && !w.deleted && (w.fullScreen || intersects(w)))
    readonly property bool attentionPending: controller.attentionOwners.some(w => groups.some(row => row.includes(w)))
    readonly property bool fullscreen: foreground.some(w => w && !w.deleted && w.fullScreen)
    readonly property bool available: count > 0 || footer > 0
    readonly property bool wanted: controller.running && !controller.locked && available && !fullscreen && !blocked &&
        !controller.overviewScreen &&
        (comparing || attentionPending || movingHere || (showExternalDrop && controller.fileDrag.panelTask) || (fileNear && !fileStageOpened) || dragging || !!lifted || menuOpen || revealed || (controller.recent && !covered))

    flags: Qt.BypassWindowManagerHint | Qt.FramelessWindowHint | Qt.WindowDoesNotAcceptFocus
    title: "KStage"
    color: "transparent"
    readonly property int surfaceLength: Math.max(1, Math.min(length, controller.maxGroups * pitch + Math.max(64, footer)))
    width: horizontal ? surfaceLength : crossSize
    height: horizontal ? crossSize : surfaceLength
    x: Math.round(area.x + (horizontal ? (area.width - width) * alignment : farSide ? area.width - width : 0))
    y: Math.round(area.y + (!horizontal ? (area.height - height) * alignment : farSide ? area.height - height : 0))
    visible: wanted || shelf.opacity > 0
    function updateMask() {
        if (disposing !== false || typeof cell !== "function") return
        const rects = []
        if (wanted) {
            function addCardBounds(slot) {
                const projected = viewport.mapToItem(shelf, slot)
                const left = Math.min(slot.x, projected.x)
                const top = Math.min(slot.y, projected.y)
                rects.push(Qt.rect(left, top, Math.max(slot.x + slot.width, projected.x + projected.width) - left,
                                  Math.max(slot.y + slot.height, projected.y + projected.height) - top))
            }
            for (let i = 0; i < count; ++i) {
                addCardBounds(rowBox(start + i, 0, thickness + 5, 3))
            }
            if (expanded && expanded.present && expanded.members.length > 1)
                addCardBounds(cell(0, expanded.position + expanded.inset, expanded.fanExtent, expanded.span))
            for (let i = 0; i < cards.count; ++i) {
                const button = cards.itemAt(i)?.addButton
                if (button?.visible) rects.push(Qt.rect(button.x, button.y, button.width, button.height))
            }
            if (showPark) rects.push(parkGroup.box)
            if (showDetach) rects.push(detachWindow.box)
        }
        if (stateModel) stateModel.mask(strip, rects)
    }
    onEdgeChanged: {
        if (!settle || !handoff) return
        clearLift()
        menuClient = null
        revealed = false
        queueLayout()
    }
    function queueLayout() {
        Qt.callLater(strip.syncCards)
        Qt.callLater(strip.updateMask)
    }
    onGroupsChanged: queueLayout()
    onStartChanged: queueLayout()
    onContentTopChanged: queueLayout()
    onFooterChanged: queueLayout()
    onShowParkChanged: Qt.callLater(strip.updateMask)
    onShowDetachChanged: Qt.callLater(strip.updateMask)
    onCountChanged: queueLayout()
    onPitchChanged: queueLayout()
    onRowLayoutChanged: queueLayout()
    onCardWidthChanged: queueLayout()
    onVisibleChanged: queueLayout()
    // One live thumbnail follows the grab. Its surface stays the same size
    // throughout the gesture, so pointer updates never resize a Wayland buffer.
    property var lifted: null
    property bool liftReady: false
    property var liftRow: []
    property rect liftOrigin
    property rect liftStart
    property rect liftEnd
    property real landing: 0
    property bool sorting: false
    property bool handingOff: false
    property bool accepting: false
    readonly property rect liftRect: Qt.rect(
        liftStart.x + (liftEnd.x - liftStart.x) * landing,
        liftStart.y + (liftEnd.y - liftStart.y) * landing,
        liftStart.width + (liftEnd.width - liftStart.width) * landing,
        liftStart.height + (liftEnd.height - liftStart.height) * landing)

    function clearLift() {
        settle.stop()
        handoff.stop()
        lifted = null
        liftReady = false
        liftRow = []
        landing = 0
        handingOff = false
        sorting = false
    }
    function cancelInteraction(animateReturn = false) {
        if (dragHandle) dragHandle.finish()
        if (animateReturn && lifted && !lifted.deleted && motionTime > 0) dropLift(false, -1)
        else clearLift()
        menuClient = null
        revealed = false
        panning = false
        dragging = false
    }
    function follow(client, card, origin, dx, dy, reorder, accept) {
        if (!client || client.deleted) return
        if (lifted !== client || handingOff || settle.running) {
            clearLift()
            liftOrigin = card.bounds(client)
            liftRow = [client, ...card.members.filter(w => w !== client)]
            lifted = client
        }
        sorting = reorder
        accepting = accept
        // Grow around the original point of contact rather than the center.
        const gain = reorder ? 1 : 1 + Math.min(1.35, Math.max(0, dx) / (thickness * 1.65))
        const cross = farSide ? -dx : dx
        liftStart = Qt.rect(origin.x + (horizontal ? dy : cross) + (liftOrigin.x - origin.x) * gain,
                            origin.y + (horizontal ? cross : dy) + (liftOrigin.y - origin.y) * gain,
                            liftOrigin.width * gain, liftOrigin.height * gain)
    }
    function dropLift(join, to) {
        if (!lifted) return
        if (join) {
            handingOff = true
            handoff.restart()
        } else {
            const index = to >= 0 ? to : groups.findIndex(row => row.includes(lifted))
            liftEnd = slotBounds(groups, lifted, index, start, contentTop)
            if (to < 0) {
                const original = findCard(lifted)
                if (original) liftEnd = original.bounds(lifted)
            }
            settle.restart()
        }
    }
    NumberAnimation {
        id: settle
        target: strip
        property: "landing"
        from: 0
        to: 1
        duration: Math.round(strip.motionTime * 0.76)
        easing.type: strip.ukeStageEasing
        onFinished: strip.clearLift()
    }
    Timer {
        id: handoff
        interval: Math.max(32, Math.min(70, strip.motionTime * 0.16))
        onTriggered: strip.clearLift()
    }
    Window {
        id: floating
        flags: Qt.BypassWindowManagerHint | Qt.FramelessWindowHint |
               Qt.WindowTransparentForInput | Qt.WindowDoesNotAcceptFocus
        color: "transparent"
        // Map with the strip so Plasma's window-opening animation never
        // fades in a moving drag image. Idle surfaces have no thumbnail.
        visible: strip.visible
        readonly property bool carrying: !!strip.lifted && !strip.lifted.deleted && strip.wanted
        onFrameSwapped: if (carrying && !strip.liftReady) strip.liftReady = true
        width: carrying ? Math.ceil(strip.cardWidth * 2.6 + 24) : 1
        height: carrying ? Math.ceil(strip.cardHeight * 2.1 + 60) : 1
        x: carrying ? Math.round(strip.x + strip.liftRect.x + (strip.liftRect.width - width) / 2) : strip.x
        y: carrying ? Math.round(strip.y + strip.liftRect.y + (strip.liftRect.height - height + 36) / 2) : strip.y
        Item {
            id: movingPile
            x: strip.x + strip.liftRect.x - floating.x
            y: strip.y + strip.liftRect.y - floating.y
            width: strip.liftRect.width
            height: strip.liftRect.height
            opacity: strip.handingOff ? 0 : 1 - Math.pow(strip.landing, 6)
            Behavior on opacity {
                enabled: strip.handingOff
                NumberAnimation { duration: handoff.interval }
            }
            Repeater {
                model: floating.carrying ? Math.min(strip.liftRow.length, 3) : 0
                delegate: WM.WindowThumbnail {
                    required property int index
                    readonly property var member: strip.liftRow[index]
                    client: member && !member.deleted ? member : null
                    width: movingPile.width
                    height: movingPile.height
                    x: width * index * 0.092
                    y: -height * index * 0.057
                    z: -index
                    opacity: 1 - index * 0.09
                }
            }
        }
        Rectangle {
            anchors.horizontalCenter: parent.horizontalCenter
            y: movingPile.y + movingPile.height + 5
            width: hint.implicitWidth + 22
            height: hint.implicitHeight + 10
            radius: height / 2
            visible: floating.carrying
            opacity: strip.dragging ? 1 : 0
            Behavior on opacity { NumberAnimation { duration: strip.motionTime / 3 } }
            color: strip.accepting ? Kirigami.Theme.highlightColor : Kirigami.Theme.backgroundColor
            Text {
                id: hint
                anchors.centerIn: parent
                readonly property bool turkish: Qt.locale().name.startsWith("tr")
                text: strip.mergeTarget ? (turkish ? "+ Birleştir" : "+ Group") :
                    strip.sorting ? (strip.dragTo + 1) + " / " + strip.groups.length :
                    !strip.accepting ? (turkish ? "İptal" : "Cancel") :
                    strip.foreground.length ? (turkish ? "+ Gruba ekle" : "+ Add to group") :
                                               (turkish ? "Aç" : "Open")
                color: strip.accepting ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
            }
        }
    }
    onWantedChanged: {
        if (!wanted) menuClient = null
        queueLayout()
    }
    onMenuOpenChanged: if (!menuOpen && menuClient) menuClient = null
    Connections {
        target: WM.Workspace
        enabled: strip.menuOpen
        function onWindowActivated() { strip.menuClient = null }
    }
    onBlockedChanged: if (blocked) { revealed = false; menuClient = null }
    Component.onCompleted: queueLayout()
    Component.onDestruction: disposing = true
    function ordered(rows, scope) {
        if (scope !== orderScope) {
            orderScope = scope
            offset = 0
            menuClient = null
        }
        const keys = stateModel.order(scope, controller.rememberOrder)
        customOrder = keys.length > 0
        if (!customOrder) return rows
        return rows.map((row, index) => {
            const rank = keys.indexOf(stateModel.cardKey(row))
            return { row, rank: rank < 0 ? keys.length + index : rank }
        }).sort((a, b) => a.rank - b.rank).map(item => item.row)
    }
    function remember(rows) {
        const keys = rows.map(row => stateModel.cardKey(row))
        // Leave temporarily hidden groups (including the active one) in their old slots.
        const old = stateModel.order(orderScope, controller.rememberOrder)
        for (let i = 0; i < old.length; ++i)
            if (!keys.includes(old[i])) keys.splice(Math.min(i, keys.length), 0, old[i])
        stateModel.setOrder(orderScope, keys, controller.rememberOrder)
        customOrder = true
    }
    function moveCard(client, to) {
        const from = groups.findIndex(row => row.includes(client))
        if (from < 0 || to < 0 || to >= groups.length || from === to) return
        const rows = groups.slice()
        rows.splice(to, 0, rows.splice(from, 1)[0])
        groups = rows
        remember(rows)
    }
    function dragRowPosition(position) {
        const inwardPosition = Math.max(0, Math.min(thickness, pointerX))
        const cross = farSide ? crossSize - inwardPosition : inwardPosition
        const point = viewport.mapFromItem(shelf, horizontal ? position : cross, horizontal ? cross : position)
        return along(point.x, point.y)
    }
    function dragIndex(position) {
        return rowAt(dragRowPosition(position))
    }
    function showActions(client, y) {
        if (!client || client.deleted || !client.minimized) return
        menuY = y
        menuCanCompare = !!controller.comparisonPlan(client, strip)
        menuCanSplit = controller.stageMembers(client, strip).length > 1
        menuClient = client
        closeMenu.restart()
    }
    function wheelScroll(wheel) {
        menuClient = null
        const pixels = (horizontal && wheel.pixelDelta.x) || wheel.pixelDelta.y
        const degrees = (horizontal && wheel.angleDelta.x) || wheel.angleDelta.y
        wheelRemainder += pixels ? pixels * 120 / pitch : degrees
        const steps = Math.trunc(wheelRemainder / 120)
        if (steps) {
            wheelRemainder -= steps * 120
            scrollBy(-steps)
        }
        wheel.accepted = true
    }
    Timer {
        id: closeMenu
        interval: 8000
        onTriggered: strip.menuClient = null
    }
    Window {
        id: menu
        flags: Qt.BypassWindowManagerHint | Qt.FramelessWindowHint | Qt.WindowDoesNotAcceptFocus
        color: "transparent"
        visible: strip.menuOpen && strip.wanted
        width: Math.max(1, Math.min(264, strip.area.width - (strip.horizontal ? 0 : strip.cardWidth + 20)))
        height: Math.min(menuRows.height + 12, strip.area.height)
        x: Math.max(strip.area.x, Math.min(strip.area.x + strip.area.width - width, strip.x +
               (strip.horizontal ? strip.menuY - width / 2 : strip.farSide ? strip.width - strip.cardWidth - width - 8 : strip.cardWidth + 8)))
        y: Math.max(strip.area.y, Math.min(strip.area.y + strip.area.height - height, strip.y +
               (!strip.horizontal ? strip.menuY - height / 2 : strip.farSide ? strip.height - strip.cardHeight - height - 8 : strip.cardHeight + 8)))
        readonly property bool tr: Qt.locale().name.startsWith("tr")
        function invoke(action) {
            const client = strip.menuClient
            strip.menuClient = null
            closeMenu.stop()
            if (action === -3) return strip.controller.toggleOverview(strip.output)
            if (!client || client.deleted) return
            if (action === -4) return strip.controller.togglePin(client)
            if (action === -5) return strip.controller.compareWith(client)
            if (action === -1) {
                if (client.closeable) client.closeWindow()
            } else if (action === -2) {
                strip.stateModel.setOrder(strip.orderScope, [], strip.controller.rememberOrder)
                strip.offset = 0
                strip.controller.schedule()
            } else {
                strip.revealed = false
                strip.controller.request(action, client)
            }
        }
        Rectangle {
            anchors.fill: parent
            radius: 12
            color: Kirigami.Theme.backgroundColor
            border.color: Kirigami.Theme.disabledTextColor
            Flickable {
                id: menuScroll
                anchors.fill: parent
                anchors.margins: 6
                contentWidth: width
                contentHeight: menuRows.height
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                onVisibleChanged: if (visible) contentY = 0
                Column {
                    id: menuRows
                    width: menuScroll.width
                    Text {
                        width: parent.width
                        leftPadding: 12
                        rightPadding: 12
                        height: 34
                        verticalAlignment: Text.AlignVCenter
                        text: strip.menuClient ? strip.menuClient.caption : ""
                        elide: Text.ElideRight
                        textFormat: Text.PlainText
                        color: Kirigami.Theme.disabledTextColor
                    }
                    Repeater {
                        model: [
                            { label: menu.tr ? "Aç" : "Open", icon: "window-restore", action: strip.controller.select },
                            { label: menu.tr ? "Geçici yan yana göster" : "Show side by side",
                              icon: "view-split-left-right", action: -5 },
                            { label: menu.tr ? "Birleştir ve döşe" : "Merge and tile", icon: "view-grid", action: strip.controller.joinAndTile },
                            { label: menu.tr ? "Gruba ekle" : "Add to group", icon: "list-add", action: strip.controller.join },
                            { label: menu.tr ? "Stage’ler arasında görünür tut" : "Keep visible across Stages",
                              icon: "window-pin", action: -4 },
                            { label: menu.tr ? "Stage’i dağıt" : "Split Stage",
                              icon: "edit-cut", action: strip.controller.splitStage },
                            { label: menu.tr ? "Tüm Stage’ler" : "All Stages", icon: "view-grid", action: -3 },
                            { label: menu.tr ? "Sırayı sıfırla" : "Reset order", icon: "edit-undo", action: -2 },
                            { label: menu.tr ? "Pencereyi kapat" : "Close window", icon: "window-close", action: -1 }
                        ]
                        delegate: Rectangle {
                            required property var modelData
                            width: menuRows.width
                            height: strip.tablet ? 58 : 46
                            radius: 7
                            visible: modelData.action === -3 || modelData.action === -4 || (modelData.action === -2 ? strip.customOrder :
                                modelData.action === -1 ? !!strip.menuClient && strip.menuClient.closeable :
                                modelData.action === -5 ? strip.menuCanCompare :
                                modelData.action === strip.controller.splitStage ? strip.menuCanSplit :
                                modelData.action === strip.controller.select || strip.foreground.length > 0)
                            color: menuHit.containsMouse || menuHit.pressed ? Kirigami.Theme.highlightColor : "transparent"
                            Accessible.role: Accessible.MenuItem
                            Accessible.name: modelData.label
                            Accessible.onPressAction: menu.invoke(modelData.action)
                            Kirigami.Icon {
                                source: modelData.icon
                                x: 12
                                width: 22
                                height: width
                                anchors.verticalCenter: parent.verticalCenter
                            }
                            Text {
                                x: 48
                                width: parent.width - x - 8
                                elide: Text.ElideRight
                                anchors.verticalCenter: parent.verticalCenter
                                text: modelData.label
                                color: menuHit.containsMouse || menuHit.pressed ? Kirigami.Theme.highlightedTextColor :
                                    modelData.action === -1 ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
                            }
                            MouseArea {
                                id: menuHit
                                anchors.fill: parent
                                hoverEnabled: true
                                onEntered: closeMenu.restart()
                                onClicked: menu.invoke(modelData.action)
                            }
                        }
                    }
                }
            }
        }
    }
    Timer {
        interval: 320
        running: strip.dragFrom >= 0 && strip.groups.length > strip.count
        repeat: true
        onTriggered: {
            if (strip.pointerY < strip.contentTop + 16) strip.scrollBy(-1)
            else if (strip.pointerY > strip.contentTop + strip.cardSpan - 20) strip.scrollBy(1)
            strip.dragTo = strip.dragIndex(strip.pointerY)
        }
    }
    function cardAt(point) {
        // Leave the physical screen border and all inter-card gaps to KWin.
        const dx = inward(point.x - x, point.y - y)
        if (blocked || (!visible && !fileNear) || !wanted || fullscreen || scrollingRows || menuOpen || dx < 16 || dx >= thickness + 3) return null
        for (let i = 0; i < cards.count; ++i) {
            const card = cards.itemAt(i)
            if (!card || !card.present) continue
            const local = card.mapFromItem(shelf, point.x - x, point.y - y)
            const dy = along(local.x, local.y)
            if (dy >= card.inset + 4 && dy < card.inset + card.span - 4) return card.members[0]
        }
        return null
    }
    function overDetach(point) {
        const d = inward(point.x - x, point.y - y)
        return visible && !blocked && !fullscreen && showDetach && d >= 16 && d < thickness + 3 &&
            detachWindow.contains(Qt.point(point.x - x - detachWindow.x, point.y - y - detachWindow.y))
    }
    function sameRow(a, b) {
        return a.length === b.length && a.every((window, index) => window === b[index])
    }
    function syncCards() {
        if (disposing !== false) return
        // Keep each surviving thumbnail attached to its window across row changes.
        if (!controller || !cards) return
        const rows = controller.running && visible ? groups.slice(firstRow, lastRow) : []
        const pool = []
        for (let i = 0; i < cards.count; ++i) {
            const card = cards.itemAt(i)
            if (card && typeof card.showRow === "function") pool.push(card)
        }
        function takeMatching(predicate) {
            const index = pool.findIndex(predicate)
            return index < 0 ? null : pool.splice(index, 1)[0]
        }
        const matches = rows.map(row => takeMatching(c => c.present && strip.sameRow(c.members, row)))
        for (let i = 0; i < rows.length; ++i) {
            if (!matches[i])
                matches[i] = takeMatching(c => c.present && c.members.some(w => rows[i].includes(w)))
        }
        for (let i = 0; i < rows.length; ++i) {
            let card = matches[i]
            if (!card) {
                const free = pool.findIndex(c => !c.members.length)
                const retired = pool.findIndex(c => !c.present && !c.held)
                const slot = free >= 0 ? free : retired >= 0 ? retired : pool.findIndex(c => !c.held)
                if (slot >= 0) card = pool.splice(slot, 1)[0]
            }
            if (card) card.showRow(i + firstRow - start, rows[i])
        }
        for (const card of pool) card.retire()
        arrivals.clear()
    }
    function scrollBy(amount) {
        offset = Math.max(0, Math.min(groups.length - count, start + amount))
        if (touchTimeout.running) touchTimeout.restart()
    }
    // Fit the actual aspect ratio. An anchored edge stays fixed even for
    // a portrait window beside a landscape one, including during hover.
    function thumbnail(w, index, total) {
        const stacked = total > 1
        const inset = stacked ? Math.min(2, index) * 0.06 : 0
        const fitW = cardWidth * (stacked ? 0.80 : 0.94)
        const fitH = cardHeight * 0.74
        const ratio = w && !w.deleted && w.height ? Math.max(0.001, w.width / w.height) : 1
        const tw = Math.min(fitW, fitH * ratio)
        const th = tw / ratio
        const offset = 5 + inset * thickness
        const sx = horizontal ? (cardWidth - tw) / 2 + inset * cardWidth * 0.4 :
                   farSide ? cardWidth - tw - offset : offset
        const sy = horizontal ? (farSide ? cardHeight - th - offset : offset) :
                   (cardHeight - th) / 2 - inset * cardHeight * 0.7
        return Qt.rect(sx, sy, tw, th)
    }
    function fanLayout(row) {
        if (row.length < 2) return []
        const collapsed = row.map((w, i) => thumbnail(w, i, row.length))
        const sizes = collapsed.map(box => horizontal ? box.height : box.width)
        const room = Math.max(1, (crossSize - 8) / 1.10)
        const gap = Math.min(12, Math.max(5, spacing * 0.55), Math.max(0, (room - 5) / (2 * row.length)))
        const size = sizes.reduce((sum, width) => sum + width, 0)
        const fit = Math.max(0.01, Math.min(1, (room - 5 - gap * (row.length - 1)) / size))
        let offset = 5
        return collapsed.map((box, i) => {
            const width = box.width * fit
            const height = box.height * fit
            const x = horizontal ? (cardWidth - width) / 2 :
                farSide ? cardWidth - offset - width : offset
            const y = !horizontal ? (cardHeight - height) / 2 :
                farSide ? cardHeight - offset - height : offset
            offset += sizes[i] * fit + gap
            return Qt.rect(x, y, width, height)
        })
    }
    function slotCorners(rows, w, index, previousStart, top) {
        const row = rows[index] || []
        const slot = Math.max(0, Math.min(capacity - 1, index - previousStart))
        const layout = rows === groups ? rowLayout : layoutRows(rows)
        const target = Math.min(layout.length - 1, previousStart + slot)
        const position = top + rowOffset(target, layout) - rowOffset(previousStart, layout) - layout[target].inset
        const origin = cell(3, position, thickness, pitch - spacing)
        const rect = thumbnail(w, Math.max(0, row.indexOf(w)), row.length)
        if (!controller.flat && !controller.sharedTilt) {
            tiltSample.x = origin.x
            tiltSample.y = origin.y
            return corners(rect, tiltSample)
        }
        return corners(Qt.rect(origin.x + rect.x, origin.y + rect.y, rect.width, rect.height), viewport)
    }
    function slotBounds(rows, w, index, previousStart, top) {
        const rect = bounds(slotCorners(rows, w, index, previousStart, top))
        return Qt.rect(rect.x - x, rect.y - y, rect.width, rect.height)
    }
    function findCard(w) {
        for (let i = 0; i < cards.count; ++i) {
            const card = cards.itemAt(i)
            if (card && card.present && card.members.includes(w)) return card
        }
        return null
    }
    function depart(w) {
        const card = findCard(w)
        if (card && ukeStageFlight && flightAccepted && card.members.every(m => !m || m.deleted || !m.minimized))
            card.inFlight = true
    }
    // Hand off only the windows that are actually in a compositor flight.
    // Previously parked members keep drawing while a window joins their stack.
    readonly property var arrivals: new Map()
    property var flying: []
    readonly property var flights: new Map()
    property var pendingFlight: null
    property rect flightArea
    function corners(rect, item = null) {
        const points = [Qt.point(rect.x, rect.y), Qt.point(rect.x + rect.width, rect.y),
            Qt.point(rect.x + rect.width, rect.y + rect.height), Qt.point(rect.x, rect.y + rect.height)]
        return item ? points.map(p => {
            const q = item.mapToItem(shelf, p)
            return Qt.point(q.x + x, q.y + y)
        }) : points
    }
    function bounds(points) {
        const xs = points.map(p => p.x)
        const ys = points.map(p => p.y)
        const left = Math.min(...xs)
        const top = Math.min(...ys)
        return Qt.rect(left, top, Math.max(...xs) - left, Math.max(...ys) - top)
    }
    function beginModePlacement() {
        modePlacement = true
        placementFade.stop()
        ukeStageFlight = false
        flightAccepted = false
        pendingFlight = null
        ukeStageLayouts = ""
        arrivals.clear()
        for (const flight of flights.values()) flight.destroy()
        flights.clear()
        flying = []
    }
    property bool modePlacement: true
    function endModePlacement() {
        if (controller.running) placementFade.restart()
    }
    Timer {
        id: placementFade
        interval: strip.motionTime + 16
        onTriggered: strip.modePlacement = false
    }
    function startFlight(plan, duration) {
        const previous = flights.get(plan.client)
        if (previous) {
            plan.from = previous.corners
            previous.destroy()
        }
        const path = bounds(plan.from.concat(plan.to))
        const outputBounds = output.geometry
        const left = Math.max(outputBounds.x, Math.floor(Math.min(path.x - 80, flying.length ? flightArea.x : Infinity)))
        const top = Math.max(outputBounds.y, Math.floor(Math.min(path.y - 80, flying.length ? flightArea.y : Infinity)))
        const right = Math.min(outputBounds.x + outputBounds.width,
            Math.ceil(Math.max(path.x + path.width + 80, flying.length ? flightArea.x + flightArea.width : -Infinity)))
        const bottom = Math.min(outputBounds.y + outputBounds.height,
            Math.ceil(Math.max(path.y + path.height + 80, flying.length ? flightArea.y + flightArea.height : -Infinity)))
        flightArea = Qt.rect(left, top, Math.max(1, right - left), Math.max(1, bottom - top))
        if (!previous) flying = flying.concat(plan.client)
        const item = flightComponent.createObject(flightSurface.contentItem, Object.assign({}, plan, {
            duration, curve: ukeStageEasing, cornerRadius: controller.cornerRadius
        }))
        if (!item) {
            flights.delete(plan.client)
            flying = flying.filter(w => w !== plan.client)
            return
        }
        flights.set(plan.client, item)
        item.finished.connect(() => {
            if (flights.get(plan.client) !== item) return
            flights.delete(plan.client)
            flying = flying.filter(w => w !== plan.client)
            item.destroy()
        })
    }
    Window {
        id: flightSurface
        flags: Qt.BypassWindowManagerHint | Qt.FramelessWindowHint |
               Qt.WindowTransparentForInput | Qt.WindowDoesNotAcceptFocus
        color: "transparent"
        visible: strip.flying.length > 0
        x: strip.flightArea.x
        y: strip.flightArea.y
        width: visible ? strip.flightArea.width : 1
        height: visible ? strip.flightArea.height : 1
    }
    Component {
        id: flightComponent
        WindowFlight { origin: Qt.point(flightSurface.x, flightSurface.y) }
    }
    function arrive(w) {
        if (flightAccepted && motionTime > 0 && !flights.has(w))
            arrivals.set(w, Date.now() + motionTime)
    }
    property bool flightAccepted: false
    function acceptFlight(duration) {
        if (duration > 0) {
            ukeStageMillis = duration
            flightAccepted = true
            if (pendingFlight) startFlight(pendingFlight, duration)
        }
        pendingFlight = null
    }
    function setDestination(rows, w, previousStart = start, top = contentTop, origin = null) {
        const index = rows.findIndex(row => row.includes(w))
        let stageQuad = slotCorners(rows, w, index, previousStart, top)
        if (w.minimized && handingOff && liftRow.includes(w)) {
            const layer = Math.max(0, Math.min(2, liftRow.indexOf(w)))
            stageQuad = corners(Qt.rect(x + liftRect.x + liftRect.width * layer * 0.092,
                y + liftRect.y - liftRect.height * layer * 0.057, liftRect.width, liftRect.height))
        } else if (origin) {
            stageQuad = origin
        } else if (w.minimized) {
            const original = findCard(w)
            if (original) stageQuad = original.quad(w)
        }
        const rect = bounds(stageQuad)
        ukeStageWidth = rect.width
        ukeStageHeight = rect.height
        ukeStageX = rect.x + rect.width / 2
        ukeStageY = rect.y + rect.height / 2
        flightAccepted = false
        ukeStageFlight = index >= 0
        pendingFlight = null
        if (ukeStageFlight) {
            const parking = !w.minimized
            const desktop = corners(w.frameGeometry)
            const visibleSlot = index >= previousStart && index < previousStart + capacity
            const targetVisible = visibleSlot && wanted
            if (ukeStageDuration > 0 && (targetVisible || origin || flights.has(w)) &&
                !w.fullScreen && w.width > 0 && w.height > 0 && rect.width > 1 && rect.height > 1) {
                pendingFlight = { client: w, parking, from: parking ? desktop : stageQuad,
                    to: parking ? stageQuad : desktop, targetVisible }
            }
            if (pendingFlight && typeof stateModel.prepareQuadFlight === "function") {
                stateModel.prepareQuadFlight(w, rect, ukeStageDuration, ukeStageEasing)
            } else {
                pendingFlight = null
                stateModel.prepareFlight(w, rect, ukeStageDuration, ukeStageEasing)
            }
        }
    }
    function centerWindow(w) {
        if (!w.moveable || w.move || w.resize || w.fullScreen || w.maximizeMode || w.tile ||
            w.width >= area.width || w.height >= area.height) return
        const margin = controller.recent && (horizontal ? area.height - w.height : area.width - w.width) > thickness + 30
            ? thickness + 10 : 0
        const shift = (farSide ? -1 : 1) * margin / 2
        stateModel.center(w, Qt.rect(Math.round(area.x + (area.width - w.width) / 2 + (horizontal ? 0 : shift)),
                                     Math.round(area.y + (area.height - w.height) / 2 + (horizontal ? shift : 0)),
                                     w.width, w.height))
    }
    function comparisonLayout(windows, bounds) {
        const columns = Math.ceil(Math.sqrt(windows.length))
        const rows = Math.ceil(windows.length / columns)
        const gap = 8
        const layout = []
        for (let i = 0; i < windows.length; ++i) {
            const window = windows[i]
            if (!window.moveable || window.fullScreen || window.move || window.resize) return null
            const row = Math.floor(i / columns)
            const col = i % columns
            const across = Math.min(columns, windows.length - row * columns)
            const cellWidth = Math.floor((bounds.width - gap) / across)
            const cellHeight = Math.floor((bounds.height - gap) / rows)
            const width = window.resizeable ? cellWidth - gap : window.width
            const height = window.resizeable ? cellHeight - gap : window.height
            if (width > cellWidth - gap || height > cellHeight - gap || width < Math.max(1, window.minSize.width) ||
                height < Math.max(1, window.minSize.height)) return null
            const x = Math.round(bounds.x + gap + col * cellWidth + (cellWidth - gap - width) / 2)
            const y = Math.round(bounds.y + gap + row * cellHeight + (cellHeight - gap - height) / 2)
            layout.push({ window, rect: Qt.rect(x, y, width, height) })
        }
        return layout
    }
    function arrange(front, oldFront) {
        // Keep the previous group on the left. Only an explicit + reflows it.
        const previous = oldFront.filter(w => front.includes(w))
        const windows = previous.concat(front.filter(w => !previous.includes(w)))
        const columns = Math.ceil(Math.sqrt(windows.length))
        const rows = Math.ceil(windows.length / columns)
        const gap = 8
        const inset = controller.recent && (count || controller.groupButton) &&
            (horizontal ? area.height > thickness + rows * 240 : area.width > thickness + columns * 360) ? thickness + 10 : 0
        const span = area.width - (horizontal ? 0 : inset) - gap
        const availableHeight = area.height - (horizontal ? inset : 0) - gap
        ukeStageLayouts = "|" + windows.map(w => [w.x, w.y, w.width, w.height].join(",")).join("|") + "|"
        layoutTimeout.restart()
        for (let i = 0; i < windows.length; ++i) {
            const w = windows[i]
            if (!w || w.deleted || w.fullScreen || w.move || w.resize) continue
            const row = Math.floor(i / columns)
            const col = i % columns
            const across = Math.min(columns, windows.length - row * columns)
            const x = area.x + (edge === 0 ? inset : 0) + gap + Math.floor(col * span / across)
            const y = area.y + (edge === 2 ? inset : 0) + gap + Math.floor(row * availableHeight / rows)
            const width = Math.max(1, Math.floor(span / across) - gap)
            const height = Math.max(1, Math.floor(availableHeight / rows) - gap)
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
    readonly property bool trackCursor: available && !fullscreen && !touchTimeout.running &&
        (!controller.recent || covered || revealed)
    function revealForPointer(point) {
        const cross = inward(point.x - x, point.y - y)
        const pos = along(point.x - area.x, point.y - area.y)
        if (pos >= 0 && pos < length && cross >= 0 && cross <= 2) revealed = true
        if (cross < 0 || cross > crossSize || pos < 0 || pos >= length) revealed = false
    }

    Item {
        id: shelf
        anchors.fill: parent
        opacity: strip.wanted ? 1 : 0
        enabled: strip.wanted
        transform: Translate {
            x: strip.wanted || strip.modePlacement || strip.horizontal ? 0 : strip.farSide ? strip.width : -strip.width
            y: strip.wanted || strip.modePlacement || !strip.horizontal ? 0 : strip.farSide ? strip.height : -strip.height
            Behavior on y {
                enabled: !strip.modePlacement
                NumberAnimation { duration: strip.motionTime; easing.type: strip.ukeStageEasing }
            }
            Behavior on x {
                enabled: !strip.modePlacement
                NumberAnimation { duration: strip.motionTime; easing.type: strip.ukeStageEasing }
            }
        }
        Behavior on opacity { NumberAnimation { duration: strip.motionTime; easing.type: strip.ukeStageEasing } }
        Rectangle {
            // Keep the position indicator outside the card drop targets.
            readonly property real span: strip.cardSpan - strip.spacing
            readonly property rect bar: strip.cell(0, strip.contentTop, 3, Math.max(0, span))
            x: bar.x
            y: bar.y
            width: bar.width
            height: bar.height
            radius: 1.5
            color: "#66000000"
            opacity: strip.count && strip.count < strip.groups.length ? 1 : 0
            Behavior on opacity { NumberAnimation { duration: strip.motionTime; easing.type: strip.ukeStageEasing } }
            Rectangle {
                readonly property real portion: strip.count / Math.max(1, strip.groups.length)
                readonly property real progress: strip.viewRow / Math.max(1, strip.groups.length)
                width: parent.width * (strip.horizontal ? portion : 1)
                height: parent.height * (strip.horizontal ? 1 : portion)
                x: strip.horizontal ? parent.width * progress : 0
                y: strip.horizontal ? 0 : parent.height * progress
                radius: parent.radius
                color: "#eeffffff"
            }
        }
        component FooterAction: Rectangle {
            id: action
            required property rect box
            required property string label
            property bool dropHot: false
            property alias labelItem: caption
            signal invoked()
            opacity: enabled ? 1 : 0
            Behavior on opacity { NumberAnimation { duration: strip.motionTime; easing.type: strip.ukeStageEasing } }
            x: box.x
            y: box.y
            width: box.width
            height: box.height
            radius: Math.min(width, height) / 2
            readonly property bool hot: hitArea.containsMouse || hitArea.pressed || dropHot
            color: hot ? Kirigami.Theme.highlightColor : "#e6242931"
            Behavior on color { ColorAnimation { duration: strip.motionTime / 3 } }
            border.color: "#66ffffff"
            Accessible.role: Accessible.Button
            Accessible.name: label
            Accessible.onPressAction: if (action.enabled) action.invoked()
            Text {
                id: caption
                anchors.centerIn: parent
                horizontalAlignment: Text.AlignHCenter
                width: Math.max(1, parent.width - 10)
                fontSizeMode: Text.HorizontalFit
                minimumPixelSize: 9
                text: action.label
                color: action.hot ? Kirigami.Theme.highlightedTextColor : "white"
            }
            MouseArea {
                id: hitArea
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: action.invoked()
            }
        }
        FooterAction {
            id: detachWindow
            enabled: strip.showDetach && strip.footer > 0
            box: strip.footerBox(true)
            readonly property bool turkish: Qt.locale().name.startsWith("tr")
            label: turkish ? "Pencereyi ayır" : "Separate window"
            dropHot: (strip.movingHere || strip.showExternalDrop) &&
                strip.overDetach(strip.showExternalDrop ? strip.filePoint : strip.controller.movePoint)
            onInvoked: {
                const active = strip.controller.owner(WM.Workspace.activeWindow)
                if (!strip.foreground.includes(active)) return
                strip.revealed = false
                strip.controller.request(strip.controller.detach, active)
            }
        }
        FooterAction {
            id: parkGroup
            enabled: strip.showPark && strip.footer > 0
            box: strip.footerBox(false)
            readonly property bool turkish: Qt.locale().name.startsWith("tr")
            label: strip.comparing ? (turkish ? "Yan yanayı kapat" : "End side by side") :
                (turkish ? "Kenara al" : "Set aside")
            onInvoked: park()
            function park() {
                if (strip.comparing) return strip.controller.closeComparison()
                if (strip.foreground.length < 2) return
                strip.revealed = false
                strip.controller.request(strip.controller.desktop, strip.foreground[0])
            }
        }
        Item {
            x: strip.horizontal ? strip.contentTop : 0
            y: strip.horizontal ? 0 : strip.contentTop
            width: strip.horizontal ? strip.cardSpan : strip.width
            height: strip.horizontal ? strip.height : strip.cardSpan
            clip: strip.scrollingRows
            Item {
                width: strip.width
                height: strip.height
                x: -parent.x
                y: -parent.y
                id: viewport
                Item {
                    id: tiltSample
                    transform: Rotation {
                        origin.x: strip.horizontal ? strip.cardWidth / 2 : strip.farSide ? strip.cardWidth - 5 : 5
                        origin.y: !strip.horizontal ? strip.cardHeight / 2 : strip.farSide ? strip.cardHeight - 5 : 5
                        axis.x: strip.horizontal ? 1 : 0
                        axis.y: strip.horizontal ? 0 : 1
                        axis.z: 0
                        angle: strip.tiltDirection * strip.controller.tilt
                    }
                }
                // All cards share the same projection around the screen edge.
                // The footer and the scroll indicator stay in screen space.
                transform: Matrix4x4 {
                    id: sharedPlane
                    property real angle: strip.controller.flat || !strip.controller.sharedTilt ? 0 : strip.controller.tilt
                    readonly property real radians: angle * Math.PI / 180
                    readonly property real planeScale: Math.cos(radians)
                    readonly property real planeDepth: (strip.farSide ? -1 : 1) * Math.sin(radians) / strip.focalLength
                    matrix: strip.plane(planeScale, planeDepth, strip.planeX, strip.planeY)
                    onAngleChanged: if (!strip.motionTime) Qt.callLater(strip.updateMask)
                    Behavior on angle {
                        NumberAnimation {
                            duration: strip.motionTime
                            easing.type: strip.ukeStageEasing
                            onRunningChanged: if (!running) Qt.callLater(strip.updateMask)
                        }
                    }
                }
            }
        }
        Repeater {
            id: cards
            parent: viewport
            // Visible rows, the clipped entering row and their outgoing peers.
            model: strip.visible ? 2 * strip.capacity + 2 : 0
            onItemAdded: Qt.callLater(strip.syncCards)
            delegate: Item {
                id: card
                required property int index
                property var members: []
                property int slot: 0
                property int span: 0
                property int inset: 0
                property alias addButton: pair
                readonly property var fan: present && (hot || pile.spread > 0) ? strip.fanLayout(members) : []
                readonly property real fanExtent: {
                    const last = fan[fan.length - 1]
                    if (!last) return strip.thickness
                    if (strip.horizontal) return 3 + (strip.farSide ? card.height - last.y : last.y + last.height) * 1.10
                    return 3 + (strip.farSide ? card.width - last.x : last.x + last.width) * 1.10
                }
                property bool present: false
                readonly property bool held: hit.pressed
                readonly property bool liftedAway: strip.liftReady && !!strip.lifted && members.includes(strip.lifted)
                property bool inFlight: false
                function quad(client) {
                    const i = Math.max(0, members.indexOf(client))
                    return strip.corners(pile.previewBox(i), pile)
                }
                function bounds(client) {
                    const rect = strip.bounds(quad(client))
                    return Qt.rect(rect.x - strip.x, rect.y - strip.y, rect.width, rect.height)
                }
                readonly property bool highlight: members.includes(strip.dropTarget) ||
                    (present && strip.dragTo === strip.start + slot)
                readonly property bool fileHovered: present && members.includes(strip.fileTarget)
                function showRow(nextSlot, row) {
                    release.stop()
                    if (strip.modePlacement) {
                        meet.stop()
                        arriving = []
                        perspective = 1
                    }
                    const changed = !strip.sameRow(members, row)
                    if (changed && !members.some(w => row.includes(w))) {
                        present = false
                        meet.stop()
                        arriving = []
                        perspective = 1
                    }
                    const now = Date.now()
                    const pending = row.filter(w => (strip.arrivals.get(w) || 0) > now)
                    if (pending.length) {
                        arriving = arriving.filter(w => row.includes(w) && !pending.includes(w)).concat(pending)
                        const deadline = Math.max(...pending.map(w => strip.arrivals.get(w)))
                        meet.interval = Math.max(1, deadline - now - 28)
                        meet.restart()
                        if (!present && pending.length === row.length && !strip.scrollingRows)
                            perspective = 0
                    } else if (changed) {
                        arriving = arriving.filter(w => row.includes(w))
                    }
                    inFlight = false
                    if (strip.scrollingRows) perspective = 1
                    if (changed) members = row
                    slot = nextSlot
                    const layout = strip.rowLayout[strip.start + slot]
                    span = layout.span
                    inset = layout.inset
                    present = true
                }
                property var arriving: []
                Timer {
                    id: meet
                    onTriggered: {
                        card.arriving = []
                        card.perspective = 1
                    }
                }
                property real perspective: 1
                Behavior on perspective {
                    enabled: targetValue === 1
                    NumberAnimation { duration: strip.motionTime * 0.48; easing.type: strip.ukeStageEasing }
                }
                function retire() {
                    if (!strip.visible) {
                        release.stop()
                        members = []
                    } else if (present) {
                        // An already-restored or regrouped window belongs to its new
                        // scene. A retired delegate may only fade a still-parked row.
                        if (members.some(w => !w || w.deleted || !w.minimized ||
                            strip.groups.some(row => row.includes(w) && !strip.sameRow(row, members)))) {
                            release.stop()
                            members = []
                        } else release.restart()
                    }
                    present = false
                }
                Timer {
                    id: release
                    interval: strip.motionTime
                    onTriggered: if (!card.present && !card.held) card.members = []
                }
                onHeldChanged: if (!held && !present) release.restart()
                visible: members.length > 0 && !inFlight
                enabled: present || held
                opacity: !present || inFlight ? 0 : liftedAway ? Math.pow(strip.landing, 6) : 1
                scale: present ? 1 : 0.96
                Behavior on opacity {
                    enabled: !card.inFlight && !card.liftedAway && !strip.scrollingRows
                    NumberAnimation { duration: strip.motionTime; easing.type: strip.ukeStageEasing }
                }
                Behavior on scale {
                    enabled: !strip.scrollingRows
                    NumberAnimation { duration: strip.motionTime; easing.type: strip.ukeStageEasing }
                }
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
                readonly property var dragTarget: strip.fileTarget || strip.dropTarget
                readonly property bool engaged: present && !inFlight &&
                    !members.every(w => strip.flying.includes(w)) &&
                    (dragTarget ? members.includes(dragTarget) : strip.dragHandle ? strip.dragHandle === hit :
                     hit.containsMouse || (pair.visible && pair.containsMouse))
                readonly property bool hot: strip.expanded === card
                onEngagedChanged: {
                    if (engaged) strip.expanded = card
                    else if (strip.expanded === card) strip.expanded = null
                }
                onPositionChanged: if (strip.expanded === card) Qt.callLater(strip.updateMask)
                readonly property int depth: Math.min(3, members.length)
                readonly property int sortShift: {
                    if (strip.mergeTarget || strip.dragFrom < 0 || strip.dragTo < 0 || held) return 0
                    const row = slot + strip.start
                    const stride = strip.rowLayout[strip.dragFrom]?.span + strip.spacing
                    if (row > strip.dragFrom && row <= strip.dragTo) return -stride
                    if (row < strip.dragFrom && row >= strip.dragTo) return stride
                    return 0
                }
                property real position: strip.contentTop + strip.rowOffset(slot + strip.start) -
                    strip.rowOffset(strip.viewRow) - inset + sortShift
                x: strip.horizontal ? position : strip.crossStart
                y: strip.horizontal ? strip.crossStart : position
                Behavior on position {
                    enabled: card.present && !strip.scrollingRows && !strip.modePlacement
                    NumberAnimation { duration: strip.motionTime * (strip.dragging ? 0.58 : 1); easing.type: strip.ukeStageEasing }
                }
                z: hot ? 2 : 1
                width: strip.cardWidth
                height: strip.cardHeight
                readonly property bool onPage: position + inset < strip.contentTop + strip.cardSpan &&
                    position + inset + span > strip.contentTop
                readonly property bool rendersPreviews: strip.visible && card.visible && card.opacity > 0 &&
                    (!strip.scrollingRows || onPage)

                Rectangle {
                    anchors.fill: parent
                    anchors.margins: 2
                    radius: 10
                    color: Qt.alpha(Kirigami.Theme.highlightColor, 0.26)
                    border.width: 2
                    border.color: Kirigami.Theme.highlightColor
                    opacity: card.highlight || card.fileHovered ? 1 : 0
                    Behavior on opacity { NumberAnimation { duration: strip.motionTime / 3 } }
                }

                Rectangle {
                    visible: card.present && !!strip.mergeTarget && card.members.includes(strip.mergeTarget)
                    z: 3
                    x: 4
                    y: card.height - 7
                    height: 4
                    radius: 2
                    width: (card.width - 8) * strip.mergeProgress
                    color: Kirigami.Theme.highlightColor
                }
                Item {
                    id: pile
                    anchors.fill: parent
                    property real tilt: strip.controller.flat || strip.controller.sharedTilt || card.hot ? 0 : strip.controller.tilt
                    Behavior on tilt { NumberAnimation { duration: strip.motionTime; easing.type: strip.ukeStageEasing } }
                    scale: card.highlight && !card.hot ? 0.96 : card.hot && card.members.length === 1 ? 1.10 : 1
                    transformOrigin: [Item.Left, Item.Right, Item.Top, Item.Bottom][strip.edge]
                    property real spread: card.hot && card.members.length > 1 ? 1 : 0
                    Behavior on spread { NumberAnimation { duration: strip.motionTime; easing.type: strip.ukeStageEasing } }
                    function previewBox(index) {
                        const box = strip.thumbnail(card.members[index], index, card.members.length)
                        const end = card.fan[index]
                        return !end || !spread ? box : Qt.rect(box.x + (end.x - box.x) * spread,
                            box.y + (end.y - box.y) * spread, box.width + (end.width - box.width) * spread,
                            box.height + (end.height - box.height) * spread)
                    }
                    Behavior on scale { NumberAnimation { duration: strip.motionTime; easing.type: strip.ukeStageEasing } }
                    property real straighten: card.hot && strip.controller.sharedTilt ? 1 : 0
                    Behavior on straighten { NumberAnimation { duration: strip.motionTime; easing.type: strip.ukeStageEasing } }
                    transform: [Rotation {
                        origin.x: strip.horizontal ? card.width / 2 : strip.farSide ? card.width - 5 : 5
                        origin.y: !strip.horizontal ? card.height / 2 : strip.farSide ? card.height - 5 : 5
                        axis.x: strip.horizontal ? 1 : 0
                        axis.y: strip.horizontal ? 0 : 1
                        axis.z: 0
                        angle: strip.tiltDirection * pile.tilt * card.perspective
                    }, Matrix4x4 {
                        // Undo only this preview's share of the common plane.
                        matrix: {
                            const flex = Math.max(pile.straighten, 1 - card.perspective)
                            if (!flex || !sharedPlane.angle) return strip.plane(1, 0, 0, 0)
                            const lean = sharedPlane.radians * (1 - flex)
                            const scale = Math.cos(lean) / sharedPlane.planeScale
                            const depth = (strip.farSide ? -1 : 1) * Math.sin(lean) / strip.focalLength
                            return strip.plane(scale, depth - scale * sharedPlane.planeDepth,
                                               strip.planeX - card.x, strip.planeY - card.y)
                        }
                    }]
                    AttentionBorder {
                        anchors.fill: parent
                        anchors.margins: 2
                        controller: strip.controller
                        requested: card.rendersPreviews && !card.hot && card.members.length > 1 &&
                            card.members.some(w => strip.controller.attentionOwners.includes(w))
                        z: 1
                    }
                    Repeater {
                        model: card.rendersPreviews ? (pile.spread > 0 ? card.members.length : card.depth) : 0
                        delegate: StagedThumbnail {
                            required property int index
                            cornerRadius: strip.controller.cornerRadius
                            readonly property var sourceWindow: card.members[index]
                            client: sourceWindow && !sourceWindow.deleted && sourceWindow.minimized ? sourceWindow : null
                            property real arrivalOpacity: card.arriving.includes(sourceWindow) ? 0 : 1
                            Behavior on arrivalOpacity {
                                enabled: targetValue === 1
                                NumberAnimation { duration: Math.min(64, strip.motionTime * 0.27); easing.type: Easing.OutQuad }
                            }
                            readonly property rect box: pile.previewBox(index)
                            width: box.width
                            height: box.height
                            x: box.x
                            y: box.y
                            z: -index
                            opacity: strip.flying.includes(sourceWindow) ? 0 : arrivalOpacity * (index < 3 ? 1 - index * 0.09 * (1 - pile.spread) : pile.spread)
                            AttentionBorder {
                                anchors.fill: parent
                                controller: strip.controller
                                requested: (card.hot || card.members.length === 1) &&
                                    strip.controller.attentionOwners.includes(parent.sourceWindow)
                            }
                        }
                    }
                }
                Row {
                    id: badges
                    visible: strip.controller.showIcons
                    x: strip.edge === 1 ? card.width - width - 3 : 3
                    y: strip.horizontal ? (strip.edge === 3 ? 6 : card.height - height - 6) :
                        card.inset + card.span - height - 4
                    spacing: card.hot ? 4 : 1
                    readonly property int iconSize: Math.floor(Math.min(card.width * (card.hot ? 0.31 : 0.23),
                        (card.width - 8 - Math.max(0, card.icons.length - 1) * spacing) / Math.max(1, card.icons.length)))
                    Repeater {
                        model: badges.visible ? card.icons : []
                        delegate: Kirigami.Icon {
                            required property var modelData
                            width: badges.iconSize
                            height: width
                            source: modelData ? modelData.icon : "application-x-executable"
                        }
                    }
                }
                Rectangle {
                    visible: card.members.length > 1
                    anchors.left: parent.left
                    anchors.top: parent.top
                    anchors.topMargin: (strip.horizontal ? 0 : card.inset) + 5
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
                    width: strip.horizontal ? card.span : Math.max(card.width, card.fanExtent)
                    height: strip.horizontal ? Math.max(card.height, card.fanExtent) : card.span
                    x: strip.horizontal ? card.inset : strip.farSide ? card.width - width : 0
                    y: !strip.horizontal ? card.inset : strip.farSide ? card.height - height : 0
                    hoverEnabled: true
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    cursorShape: pressed ? Qt.ClosedHandCursor : Qt.PointingHandCursor
                    property point grab
                    property real originX
                    property real originY
                    property var chosen
                    property var pressedBadge: null
                    property bool touchGrab: false
                    property bool pulled: false
                    property bool joining: false
                    property bool scrolling: false
                    property bool armed: false
                    property bool reordering: false
                    property bool showedMenu: false
                    property int startOffset: 0
                    Timer {
                        id: armDrag
                        interval: 350
                        onTriggered: hit.armed = true
                    }
                    Timer {
                        id: holdMenu
                        interval: 650
                        onTriggered: {
                            if (!hit.pressed || hit.scrolling || hit.reordering || hit.pulled) return
                            hit.showedMenu = true
                            strip.showActions(hit.chosen, hit.originY)
                        }
                    }
                    function canDrop(mouse) {
                        const point = hit.mapToItem(shelf, mouse.x, mouse.y)
                        return strip.inward(point.x, point.y) > strip.thickness + 5 &&
                            strip.x + point.x >= strip.area.x && strip.x + point.x < strip.area.x + strip.area.width &&
                            strip.y + point.y >= strip.area.y && strip.y + point.y < strip.area.y + strip.area.height
                    }
                    function finish() {
                        armDrag.stop()
                        holdMenu.stop()
                        armed = false
                        showedMenu = false
                        reordering = false
                        strip.dragHandle = null
                        strip.dragFrom = -1
                        strip.dragTo = -1
                        pulled = false
                        if (scrolling) strip.panning = false
                        scrolling = false
                        joining = false
                        chosen = null
                        pressedBadge = null
                        strip.touched = touchGrab
                        strip.dragging = false
                    }
                    Component.onDestruction: if (pressed) finish()
                    onPressed: mouse => {
                        strip.menuClient = null
                        strip.clearLift()
                        const badge = Math.floor((hit.x + mouse.x - badges.x) / (badges.iconSize + badges.spacing))
                        pressedBadge = (badges.visible && hit.y + mouse.y >= badges.y && hit.y + mouse.y <= badges.y + badges.height &&
                            badge >= 0 && badge < card.icons.length &&
                            hit.x + mouse.x - badges.x - badge * (badges.iconSize + badges.spacing) < badges.iconSize) ?
                            card.icons[badge] : null
                        chosen = pressedBadge || card.members[0]
                        if (pile.spread > 0.9 && chosen === card.members[0] &&
                            !(badges.visible && hit.y + mouse.y >= badges.y && hit.y + mouse.y < badges.y + badges.height)) {
                            const local = hit.mapToItem(pile, mouse.x, mouse.y)
                            const index = card.fan.findIndex(box => local.x >= box.x && local.x <= box.x + box.width &&
                                local.y >= box.y && local.y <= box.y + box.height)
                            chosen = card.members[index] || chosen
                        }
                        grab = hit.mapToItem(shelf, mouse.x, mouse.y)
                        originX = strip.inward(grab.x, grab.y)
                        originY = strip.along(grab.x, grab.y)
                        strip.pointerY = originY
                        startOffset = strip.start
                        touchGrab = mouse.source !== Qt.MouseEventNotSynthesized
                        strip.latchedTablet = strip.tablet
                        strip.dragHandle = hit
                        strip.dragging = true
                        if (mouse.button === Qt.LeftButton) {
                            armDrag.restart()
                            holdMenu.restart()
                        }
                    }
                    onPositionChanged: mouse => {
                        if (!pressed || !chosen || !(mouse.buttons & Qt.LeftButton)) return
                        const point = hit.mapToItem(shelf, mouse.x, mouse.y)
                        const dx = strip.inward(point.x, point.y) - originX
                        strip.pointerY = strip.along(point.x, point.y)
                        const dy = strip.pointerY - originY
                        if (Math.abs(dx) > 10 || Math.abs(dy) > 10) {
                            armDrag.stop()
                            holdMenu.stop()
                        }
                        const direct = !touchGrab || strip.count === strip.groups.length
                        if (!scrolling && !reordering && Math.abs(dy) > 10 &&
                            (armed || (direct && Math.abs(dy) > Math.abs(dx) && !canDrop(mouse)))) {
                            strip.menuClient = null
                            strip.dragFrom = strip.groups.findIndex(row => row.includes(chosen))
                            reordering = strip.dragFrom >= 0
                        }
                        if (reordering) {
                            strip.pointerX = strip.inward(point.x, point.y)
                            strip.dragTo = strip.dragIndex(strip.pointerY)
                            strip.dragHandle = hit
                            strip.follow(chosen, card, grab, dx, dy, true, true)
                            return
                        }
                        if (!pulled && Math.abs(dy) > 17 && Math.abs(dy) > Math.abs(dx)) scrolling = true
                        if (scrolling) {
                            strip.fingerRow = Math.max(0, Math.min(strip.groups.length - strip.count,
                                startOffset - dy / strip.pitch))
                            strip.panning = true
                            strip.scrollBy(Math.round(strip.fingerRow) - strip.start)
                            return
                        }
                        if (!scrolling && dx > 8 && dx > Math.abs(dy)) pulled = true
                        joining = pulled && canDrop(mouse)
                        if (pulled) strip.follow(chosen, card, grab, dx, dy, false, joining)
                    }
                    onCanceled: {
                        if (strip.lifted === chosen) strip.dropLift(false, -1)
                        finish()
                    }
                    onReleased: mouse => {
                        if (!chosen) return
                        const client = chosen
                        const app = pressedBadge
                        const sort = reordering
                        const to = strip.dragTo
                        const handled = scrolling || showedMenu
                        const point = hit.mapToItem(shelf, mouse.x, mouse.y)
                        const dragged = pulled || strip.inward(point.x, point.y) - originX > 20
                        const accept = dragged ? canDrop(mouse) : hit.contains(Qt.point(mouse.x, mouse.y))
                        const add = dragged || (mouse.modifiers & Qt.ShiftModifier)
                        const lift = !!client && strip.lifted === client
                        if (sort && mouse.button === Qt.LeftButton && strip.mergePreview(client, strip.mergeTarget)) {
                            finish()
                            return
                        }
                        if (sort && client && !client.deleted) strip.moveCard(client, to)
                        if (lift) strip.dropLift(!sort && !handled && accept && mouse.button === Qt.LeftButton, sort ? to : -1)
                        finish()
                        if (sort) return
                        if (handled || !client || client.deleted || !accept) return
                        if (mouse.button === Qt.RightButton) return strip.showActions(client, strip.along(point.x, point.y))
                        strip.revealed = false
                        if (app && !add) strip.controller.openAppOverview(app)
                        else strip.controller.request(add ? strip.controller.join : strip.controller.select, client)
                    }
                    onWheel: wheel => strip.wheelScroll(wheel)
                }
                MouseArea {
                    id: pair
                    parent: shelf
                    readonly property real side: Math.min(strip.tablet ? 48 : 40, card.width, card.height, card.span)
                    readonly property point anchor: {
                        const insetX = strip.horizontal ? card.inset : 0
                        const spanX = strip.horizontal ? card.span : card.width
                        const y = strip.controller.centerAddButton ? card.height / 2 :
                            strip.horizontal ? (strip.farSide ? side / 2 : card.height - side / 2) :
                                               card.inset + side / 2
                        return strip.projectPoint(card.x + insetX + spanX - side / 2, card.y + y)
                    }
                    x: Math.max(0, Math.min(shelf.width - width, anchor.x - width / 2))
                    y: Math.max(0, Math.min(shelf.height - height, anchor.y - height / 2))
                    width: side
                    height: side
                    z: card.hot ? 5 : 4
                    enabled: visible && card.present && shelf.enabled
                    opacity: card.opacity
                    visible: strip.controller.showAddButton && card.present && card.onPage &&
                        card.visible && strip.foreground.length > 0 && !strip.dragging && !strip.scrollingRows
                    onXChanged: if (visible) Qt.callLater(strip.updateMask)
                    onYChanged: if (visible) Qt.callLater(strip.updateMask)
                    onVisibleChanged: Qt.callLater(strip.updateMask)
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    Accessible.role: Accessible.Button
                    readonly property bool turkish: Qt.locale().name.startsWith("tr")
                    Accessible.name: strip.controller.tileOnAdd ?
                        (turkish ? "Gruba ekle ve yan yana aç" : "Add to group and arrange side by side") :
                        (turkish ? "Gruba ekle" : "Add to group")
                    function add() {
                        const w = card.members[0]
                        if (!w || w.deleted) return
                        strip.revealed = false
                        strip.controller.request(strip.controller.tileOnAdd ?
                            strip.controller.joinAndTile : strip.controller.join, w)
                    }
                    Accessible.onPressAction: add()
                    onClicked: add()
                    onWheel: wheel => strip.wheelScroll(wheel)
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
