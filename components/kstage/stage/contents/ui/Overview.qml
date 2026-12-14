// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import org.kde.kirigami.platform as Platform
import org.kde.kwin as WM

FocusScope {
    id: overview
    required property var controller
    required property var screen
    readonly property bool primary: !!screen && screen.name === controller.overviewScreen
    readonly property bool turkish: Qt.locale().name.startsWith("tr")
    property var heldWindow: null
    property point dragPoint
    property rect dragOrigin
    property point dragAnchor
    property var returningWindow: null
    property real returnProgress: 0
    property var destination: null
    property var keyboardWindow: null
    readonly property bool keyboardNavigation: controller.keyboardNavigation
    property bool touched: false
    readonly property bool tablet: Platform.Settings.tabletMode || touched
    Kirigami.Theme.colorSet: Kirigami.Theme.Window
    focus: true

    PointHandler {
        acceptedDevices: PointerDevice.TouchScreen | PointerDevice.Mouse | PointerDevice.Stylus
        property bool touchPress: false
        onActiveChanged: {
            if (active) touchPress = point.device.type === PointerDevice.TouchScreen
            else if (!overview.heldWindow) overview.touched = touchPress
        }
    }

    function previews() {
        const buttons = []
        for (let i = 0; i < sections.count; ++i) {
            const section = sections.itemAt(i)
            if (!section) continue
            for (let j = 0; j < section.cards.count; ++j) {
                const card = section.cards.itemAt(j)
                if (!card) continue
                for (let k = 0; k < card.buttons.count; ++k) {
                    const button = card.buttons.itemAt(k)
                    if (button?.live) buttons.push(button)
                }
            }
        }
        return buttons
    }

    function focusWindow(button) {
        if (!button) return
        button.forceActiveFocus(Qt.TabFocusReason)
        const view = scroll.contentItem
        const point = button.mapToItem(view.contentItem, 0, 0)
        if (point.y < view.contentY) view.contentY = Math.max(0, point.y)
        else if (point.y + button.height > view.contentY + scroll.availableHeight)
            view.contentY = Math.min(Math.max(0, view.contentHeight - scroll.availableHeight),
                                     point.y + button.height - scroll.availableHeight)
    }

    function navigate(dx, dy) {
        const buttons = previews()
        const current = buttons.find(button => button.activeFocus) ||
            buttons.find(button => button.modelData === keyboardWindow)
        if (!current) {
            focusWindow(buttons.find(button => button.stageActive) || buttons[0])
            return
        }
        const origin = current.mapToItem(overview, current.width / 2, current.height / 2)
        let best = null
        let score = Infinity
        for (const button of buttons) {
            if (button === current) continue
            const point = button.mapToItem(overview, button.width / 2, button.height / 2)
            const x = point.x - origin.x
            const y = point.y - origin.y
            const forward = x * dx + y * dy
            if (forward < 1) continue
            const cost = forward + 2 * Math.abs(y * dx - x * dy)
            if (cost < score) {
                score = cost
                best = button
            }
        }
        focusWindow(best || current)
    }

    function beginDrag(window, thumbnail, centroid) {
        returnFlight.stop()
        returningWindow = null
        const bounds = thumbnail.mapToItem(overview, Qt.rect(0, 0, thumbnail.width, thumbnail.height))
        dragOrigin = bounds
        const press = overview.mapFromItem(null, centroid.scenePressPosition)
        dragAnchor = Qt.point(Math.max(0, Math.min(bounds.width, press.x - bounds.x)),
                              Math.max(0, Math.min(bounds.height, press.y - bounds.y)))
        heldWindow = window
        move(overview.mapFromItem(null, centroid.scenePosition), window)
    }

    function move(point, source) {
        dragPoint = point
        destination = targetAt(point, source)
    }

    function targetAt(point, source) {
        if (!scroll.contains(scroll.mapFromItem(overview, point))) return null
        for (let i = 0; i < sections.count; ++i) {
            const section = sections.itemAt(i)
            if (!section?.managed || !section.contains(section.mapFromItem(overview, point))) continue
            for (let j = 0; j < section.cards.count; ++j) {
                const card = section.cards.itemAt(j)
                if (card && !controller.isPinned(card.windows[0]) && !card.windows.includes(source) && card.contains(card.mapFromItem(overview, point)))
                    return card
            }
        }
        return null
    }

    function finishDrag(source, commit) {
        if (heldWindow !== source) return
        const target = commit && destination ? destination.windows[0] : null
        if (!target && controller.effectiveDuration > 0) {
            returningWindow = heldWindow
            returnProgress = 0
            returnFlight.restart()
        }
        heldWindow = null
        destination = null
        if (target) controller.transferOverview(source, target)
    }

    Keys.onEscapePressed: overview.dismiss()
    Keys.onPressed: event => handleKey(event)
    function dismiss() {
        if (heldWindow) finishDrag(heldWindow, false)
        else controller.cancelInteractions()
    }
    function handleKey(event) {
        if (!overview.primary) return
        if (event.key === Qt.Key_Escape) {
            dismiss()
            event.accepted = true
            return
        }
        if (!overview.keyboardNavigation) {
            if (event.key === Qt.Key_Tab || event.key === Qt.Key_Backtab) event.accepted = true
            return
        }
        switch (event.key) {
        case Qt.Key_Left: overview.navigate(-1, 0); break
        case Qt.Key_Right: overview.navigate(1, 0); break
        case Qt.Key_Up: overview.navigate(0, -1); break
        case Qt.Key_Down: overview.navigate(0, 1); break
        case Qt.Key_Return:
        case Qt.Key_Enter:
            if (overview.keyboardWindow) overview.controller.activateOverview(overview.keyboardWindow)
            else overview.navigate(0, 1)
            break
        default: return
        }
        event.accepted = true
    }
    onKeyboardNavigationChanged: if (!keyboardNavigation) {
        keyboardWindow = null
        forceActiveFocus()
    }

    Rectangle {
        anchors.fill: parent
        color: Kirigami.Theme.backgroundColor
        opacity: overview.primary ? 0.97 : 0.52
        TapHandler { onTapped: overview.controller.closeOverview() }
    }

    Item {
        anchors.fill: parent
        anchors.margins: Kirigami.Units.largeSpacing
        visible: overview.primary

        Controls.Label {
            id: heading
            anchors.left: parent.left
            anchors.verticalCenter: closeButton.verticalCenter
            text: overview.controller.overviewTitle ||
                (overview.turkish ? "Tüm Stage’ler" : "All Stages")
            textFormat: Text.PlainText
            font.pointSize: Kirigami.Theme.defaultFont.pointSize * 1.45
        }

        Controls.ToolButton {
            id: closeButton
            anchors.right: parent.right
            icon.name: "dialog-close"
            text: overview.turkish ? "Kapat" : "Close"
            display: Controls.AbstractButton.IconOnly
            focusPolicy: overview.keyboardNavigation ? Qt.StrongFocus : Qt.NoFocus
            implicitWidth: Math.max(overview.tablet ? 48 : 0, implicitBackgroundWidth)
            implicitHeight: Math.max(overview.tablet ? 48 : 0, implicitBackgroundHeight)
            onClicked: overview.controller.closeOverview()
        }

        DisplayMap {
            id: displayMap
            anchors.top: closeButton.bottom
            anchors.topMargin: visible ? Kirigami.Units.smallSpacing : 0
            anchors.left: parent.left
            anchors.right: parent.right
            displays: overview.primary ? overview.controller.overviewSections : []
            here: overview.controller.overviewScreen
            keyboardNavigation: overview.keyboardNavigation
            turkish: overview.turkish
            visible: displays.length > 1 && parent.height >= Kirigami.Units.gridUnit * 16
            height: visible ? implicitHeight : 0
            onSelected: index => {
                const section = sections.itemAt(index)
                if (section)
                    scroll.contentItem.contentY = Math.max(0, Math.min(section.y, scroll.contentHeight - scroll.availableHeight))
            }
        }

        Controls.ScrollView {
            id: scroll
            anchors.top: displayMap.bottom
            anchors.topMargin: Kirigami.Units.largeSpacing
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            clip: true
            contentWidth: availableWidth
            Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff

            Column {
                width: scroll.availableWidth
                spacing: Kirigami.Units.largeSpacing

                Repeater {
                    id: sections
                    model: overview.primary ? overview.controller.overviewSections : []
                    delegate: Column {
                        id: section
                        required property var modelData
                        readonly property bool managed: modelData.managed
                        readonly property bool current: modelData.name === overview.controller.overviewScreen
                        property alias cards: cards
                        width: parent.width
                        spacing: Kirigami.Units.smallSpacing

                        Rectangle {
                            width: parent.width
                            height: displayHeading.implicitHeight + Kirigami.Units.smallSpacing * 2
                            radius: Kirigami.Units.cornerRadius
                            color: Kirigami.Theme.alternateBackgroundColor
                            border.width: 1
                            border.color: section.current ? Kirigami.Theme.highlightColor : Kirigami.Theme.disabledTextColor

                            Kirigami.Icon {
                                id: displayIcon
                                anchors.left: parent.left
                                anchors.leftMargin: Kirigami.Units.smallSpacing
                                anchors.verticalCenter: parent.verticalCenter
                                source: "video-display"
                                width: Kirigami.Units.iconSizes.small
                                height: width
                            }
                            Controls.Label {
                                id: displayHeading
                                anchors.left: displayIcon.right
                                anchors.right: parent.right
                                anchors.margins: Kirigami.Units.smallSpacing
                                anchors.verticalCenter: parent.verticalCenter
                                text: (section.current ? (overview.turkish ? "Bu ekran" : "This display") :
                                    (overview.turkish ? "Diğer ekran" : "Other display")) + " · " + section.modelData.name
                                textFormat: Text.PlainText
                                elide: Text.ElideRight
                                font.bold: true
                            }
                        }

                        Controls.Label {
                            visible: section.modelData.rows.length === 0
                            text: overview.turkish ? "Açık pencere yok" : "No open windows"
                        }

                        Flow {
                            width: parent.width
                            spacing: Kirigami.Units.smallSpacing

                            Repeater {
                                id: cards
                                model: section.modelData.rows
                                delegate: Rectangle {
                                    id: card
                                    required property var modelData
                                    readonly property var windows: modelData
                                    property alias buttons: buttons
                                    readonly property real gap: Kirigami.Units.smallSpacing
                                    readonly property real tileWidth: Math.max(100, Math.min(overview.tablet ? 210 : 175,
                                        (parent.width - gap * 3) / 3))
                                    readonly property int across: Math.max(1, Math.floor((parent.width - gap) / (tileWidth + gap)))
                                    width: Math.min(parent.width, previews.width + 2 * gap)
                                    height: previews.height + 2 * gap
                                    radius: Kirigami.Units.cornerRadius
                                    color: overview.destination === card ? Kirigami.Theme.highlightColor :
                                              Kirigami.Theme.alternateBackgroundColor
                                    border.width: 1
                                    border.color: section.modelData.active === windows[0] ?
                                        Kirigami.Theme.highlightColor : Kirigami.Theme.disabledTextColor

                                    Grid {
                                        id: previews
                                        x: card.gap
                                        y: card.gap
                                        columns: Math.min(card.across, card.windows.length)
                                        spacing: card.gap

                                        Repeater {
                                            id: buttons
                                            model: card.windows
                                            delegate: Controls.AbstractButton {
                                                id: preview
                                                required property var modelData
                                                readonly property bool live: !!modelData && !modelData.deleted
                                                width: card.tileWidth
                                                height: card.tileWidth * 0.73 + title.implicitHeight + 12
                                                readonly property bool stageActive: section.modelData.active === modelData
                                                focusPolicy: overview.keyboardNavigation ? Qt.StrongFocus : Qt.NoFocus
                                                hoverEnabled: !overview.touched
                                                Keys.onPressed: event => overview.handleKey(event)
                                                onActiveFocusChanged: if (activeFocus) {
                                                    overview.keyboardWindow = modelData
                                                }
                                                text: live ? modelData.caption : ""
                                                onClicked: overview.controller.activateOverview(modelData)
                                                background: Rectangle {
                                                    border.width: preview.activeFocus ? 2 : 0
                                                    border.color: Kirigami.Theme.focusColor
                                                    color: preview.down || preview.hovered || preview.activeFocus ?
                                                        Kirigami.Theme.highlightColor : Kirigami.Theme.backgroundColor
                                                    radius: card.gap
                                                }

                                                Loader {
                                                    id: thumbnail
                                                    anchors.left: parent.left
                                                    anchors.right: parent.right
                                                    anchors.top: parent.top
                                                    anchors.bottom: title.top
                                                    anchors.margins: card.gap
                                                    opacity: drag.active ? 0.4 : 1
                                                    active: {
                                                        const top = section.y + card.parent.y + card.y + previews.y + preview.y
                                                        const offset = scroll.contentItem.contentY
                                                        return overview.primary && preview.live && top < offset + scroll.availableHeight &&
                                                            top + preview.height > offset
                                                    }
                                                    sourceComponent: WM.WindowThumbnail { client: preview.modelData }
                                                }

                                                AttentionBorder {
                                                    anchors.fill: thumbnail
                                                    controller: overview.controller
                                                    requested: thumbnail.active &&
                                                        overview.controller.attentionOwners.includes(preview.modelData)
                                                }

                                                Controls.Label {
                                                    id: title
                                                    anchors.left: parent.left
                                                    anchors.right: parent.right
                                                    anchors.bottom: parent.bottom
                                                    anchors.margins: card.gap
                                                    text: preview.text
                                                    textFormat: Text.PlainText
                                                    elide: Text.ElideRight
                                                    color: preview.down || preview.hovered || preview.activeFocus ?
                                                        Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
                                                }

                                                Controls.ToolButton {
                                                    anchors.top: parent.top
                                                    anchors.right: parent.right
                                                    anchors.margins: card.gap
                                                    visible: preview.live
                                                    display: Controls.AbstractButton.IconOnly
                                                    icon.name: overview.controller.isPinned(preview.modelData) ?
                                                        "window-unpin" : "window-pin"
                                                    text: overview.controller.isPinned(preview.modelData) ?
                                                        (overview.turkish ? "Sabitlemeyi kaldır" : "Release pinned window") :
                                                        (overview.turkish ? "Stage’ler arasında görünür tut" : "Keep visible across Stages")
                                                    onClicked: overview.controller.togglePin(preview.modelData)
                                                }

                                                Controls.ToolButton {
                                                    anchors.top: parent.top
                                                    anchors.left: parent.left
                                                    anchors.margins: card.gap
                                                    visible: preview.live && card.windows[0] === preview.modelData &&
                                                        section.modelData.splitTargets.includes(preview.modelData)
                                                    display: Controls.AbstractButton.IconOnly
                                                    icon.name: "edit-cut"
                                                    text: overview.turkish ? "Stage’i dağıt" : "Split Stage"
                                                    Controls.ToolTip.visible: hovered
                                                    Controls.ToolTip.text: text
                                                    onClicked: overview.controller.request(overview.controller.splitStage, preview.modelData)
                                                }

                                                DragHandler {
                                                    id: drag
                                                    target: null
                                                    enabled: preview.live && !overview.controller.isPinned(preview.modelData)
                                                    onCentroidChanged: if (active && overview.heldWindow === preview.modelData)
                                                        overview.move(overview.mapFromItem(null, centroid.scenePosition), preview.modelData)
                                                    onActiveChanged: {
                                                        if (active)
                                                            overview.beginDrag(preview.modelData, thumbnail, centroid)
                                                    }
                                                    onGrabChanged: transition => {
                                                        if (transition === PointerDevice.UngrabExclusive)
                                                            overview.finishDrag(preview.modelData, true)
                                                        else if (transition === PointerDevice.CancelGrabExclusive)
                                                            overview.finishDrag(preview.modelData, false)
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    NumberAnimation {
        id: returnFlight
        target: overview
        property: "returnProgress"
        from: 0
        to: 1
        duration: Math.round(overview.controller.effectiveDuration * 0.70)
        easing.type: overview.controller.motionCurve
        onFinished: overview.returningWindow = null
    }

    Rectangle {
        id: dragPreview
        readonly property var window: overview.heldWindow || overview.returningWindow
        visible: !!window && !window.deleted
        readonly property real pointerX: Math.max(0, Math.min(overview.width - width, overview.dragPoint.x - overview.dragAnchor.x))
        readonly property real pointerY: Math.max(0, Math.min(overview.height - height, overview.dragPoint.y - overview.dragAnchor.y))
        x: pointerX + (overview.dragOrigin.x - pointerX) * overview.returnProgress
        y: pointerY + (overview.dragOrigin.y - pointerY) * overview.returnProgress
        width: overview.dragOrigin.width
        height: overview.dragOrigin.height
        radius: Kirigami.Units.cornerRadius
        border.width: 1
        border.color: Kirigami.Theme.highlightColor
        color: Kirigami.Theme.backgroundColor
        Loader {
            anchors.fill: parent
            anchors.margins: 2
            active: parent.visible
            sourceComponent: WM.WindowThumbnail { client: dragPreview.window }
        }
    }
}
