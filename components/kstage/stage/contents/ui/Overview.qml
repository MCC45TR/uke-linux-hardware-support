// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import org.kde.kwin as WM

FocusScope {
    id: overview
    required property var controller
    required property var screen
    readonly property bool primary: !!screen && screen.name === controller.overviewScreen
    readonly property bool turkish: Qt.locale().name.startsWith("tr")
    property var heldWindow: null
    property point dragPoint
    property var destination: null
    focus: true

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
                if (card && !card.windows.includes(source) && card.contains(card.mapFromItem(overview, point)))
                    return card
            }
        }
        return null
    }

    function finishDrag(source, commit) {
        if (heldWindow !== source) return
        const target = commit && destination ? destination.windows[0] : null
        heldWindow = null
        destination = null
        if (target) controller.transferOverview(source, target)
    }

    Keys.onEscapePressed: controller.cancelInteractions()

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
            onClicked: overview.controller.closeOverview()
        }

        Controls.ScrollView {
            id: scroll
            anchors.top: closeButton.bottom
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
                        property alias cards: cards
                        width: parent.width
                        spacing: Kirigami.Units.smallSpacing

                        Controls.Label {
                            width: parent.width
                            text: section.modelData.name
                            textFormat: Text.PlainText
                            elide: Text.ElideRight
                            font.bold: true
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
                                    readonly property real gap: Kirigami.Units.smallSpacing
                                    readonly property real tileWidth: Math.max(100, Math.min(175,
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
                                            model: card.windows
                                            delegate: Controls.AbstractButton {
                                                id: preview
                                                required property var modelData
                                                readonly property bool live: !!modelData && !modelData.deleted
                                                width: card.tileWidth
                                                height: card.tileWidth * 0.73 + title.implicitHeight + 12
                                                text: live ? modelData.caption : ""
                                                onClicked: overview.controller.activateOverview(modelData)
                                                background: Rectangle {
                                                    color: preview.down || preview.hovered || preview.activeFocus ?
                                                        Kirigami.Theme.highlightColor : Kirigami.Theme.backgroundColor
                                                    radius: card.gap
                                                }

                                                Loader {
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

                                                DragHandler {
                                                    id: drag
                                                    target: null
                                                    enabled: preview.live
                                                    onCentroidChanged: if (active) overview.move(centroid.scenePosition, preview.modelData)
                                                    onActiveChanged: {
                                                        if (active) {
                                                            overview.heldWindow = preview.modelData
                                                            overview.move(centroid.scenePosition, preview.modelData)
                                                        }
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

    Rectangle {
        visible: !!overview.heldWindow && !overview.heldWindow.deleted
        x: Math.max(0, Math.min(overview.width - width, overview.dragPoint.x + 14))
        y: Math.max(0, Math.min(overview.height - height, overview.dragPoint.y + 14))
        width: Math.min(260, dragTitle.implicitWidth + 2 * Kirigami.Units.largeSpacing)
        height: dragTitle.implicitHeight + 2 * Kirigami.Units.smallSpacing
        radius: Kirigami.Units.cornerRadius
        color: Kirigami.Theme.highlightColor
        Controls.Label {
            id: dragTitle
            anchors.fill: parent
            anchors.leftMargin: Kirigami.Units.largeSpacing
            anchors.rightMargin: Kirigami.Units.largeSpacing
            verticalAlignment: Text.AlignVCenter
            text: parent.visible ? overview.heldWindow.caption : ""
            textFormat: Text.PlainText
            elide: Text.ElideRight
            color: Kirigami.Theme.highlightedTextColor
        }
    }
}
