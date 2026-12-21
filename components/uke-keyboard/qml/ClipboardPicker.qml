pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Controls.Drawer {
    id: picker

    required property var nativePanel
    required property int request
    property int revision: 0
    property int pinnedCount: 0
    property bool loading: true
    property bool available: false
    property bool canClear: false
    required property int expiryMinutes
    signal expirySelected(int minutes)
    property bool editingExpiry: false
    function durationText(minutes) {
        return minutes === 60 ? qsTr("1 h") : [1, 5, 15].includes(minutes) ? qsTr("%1 min").arg(minutes) : qsTr("Off")
    }
    property bool navigationActive: false
    property list<string> previews
    required property var layoutKeys
    property Item keyLayout
    required property string localeName
    property bool searching: false
    property bool hasImages: false
    property bool showingImages: false
    readonly property alias gallery: galleryLoader.item
    function updateImages(reply, version, urls, sizes) {
        if (opened && showingImages && request === reply && version === revision
                && urls.length === sizes.length && gallery)
            gallery.populate(urls, sizes)
    }
    function toggleImages() {
        if (showingImages) {
            if (gallery && gallery.zoomed >= 0)
                gallery.zoomed = -1
            else
                showingImages = false
        } else if (opened && hasImages) {
            navigationActive = false
            showingImages = true
            nativePanel.previewClipboardImages(request, revision)
        }
    }
    property bool sharing: false
    property int shareToken: 0
    onAboutToHide: {
        showingImages = false
        sharing = false
    }
    property string query: ""
    property bool pending: false
    property list<string> matches
    property list<string> sourceRows
    readonly property bool filtering: query.length > 0
    readonly property var results: filtering ? matches : previews
    readonly property bool narrow: width < 600

    function sourceIndex(index) {
        return filtering ? Number(sourceRows[index]) : index
    }

    function refresh() {
        debounce.stop()
        matches = []
        sourceRows = []
        navigationActive = false
        pending = query.length > 0 && visible && !loading
        if (pending)
            debounce.restart()
        choices.positionViewAtBeginning()
    }
    onQueryChanged: refresh()
    onSearchingChanged: if (!searching) query = ""
    Timer {
        id: debounce
        interval: 65
        onTriggered: picker.nativePanel.filterClipboard(picker.request, picker.revision, picker.query)
    }

    function updateMatches(reply, version, text, rows, captions) {
        if (!visible || !searching || !filtering || reply !== request || revision !== version
                || text !== query || rows.length !== captions.length)
            return
        sourceRows = rows
        matches = captions
        pending = false
        choices.positionViewAtBeginning()
    }

    function colorInfo(value) {
        let hex = value.trim()
        let rgb
        if (/^#([0-9a-f]{3}|[0-9a-f]{6})$/i.test(hex)) {
            if (hex.length === 4)
                hex = "#" + Array.from(hex.slice(1)).map(c => c + c).join("")
            hex = hex.toUpperCase()
            rgb = [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16))
        } else {
            const m = /^rgb\(\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})\s*\)$/i.exec(hex)
            if (!m) return null
            rgb = m.slice(1).map(n => Number(n))
            if (rgb.some(n => n > 255)) return null
            hex = "#" + rgb.map(n => n.toString(16).padStart(2, "0")).join("").toUpperCase()
        }
        return {hex, rgb: "rgb(" + rgb.join(", ") + ")"}
    }

    function updateHistory(reply, newRevision, serviceAvailable, clearAllowed, pins, labels, images = false) {
        if (!visible || reply !== request || newRevision < revision)
            return
        showingImages = false
        sharing = false
        hasImages = images
        revision = newRevision
        available = serviceAvailable
        canClear = clearAllowed
        pinnedCount = pins
        previews = labels
        if (choices.currentIndex >= previews.length)
            choices.currentIndex = Math.max(0, previews.length - 1)
        loading = false
        refresh()
    }

    function moveSelection(delta) {
        if (editingExpiry || sharing) return
        if (showingImages) {
            gallery?.moveSelection(delta)
            return
        }
        if (!results.length)
            return
        if (!navigationActive) {
            navigationActive = true
            choices.currentIndex = delta < 0 ? results.length - 1 : 0
        } else {
            choices.currentIndex = (choices.currentIndex + delta + results.length) % results.length
        }
        choices.positionViewAtIndex(choices.currentIndex, ListView.Contain)
    }

    function activateSelection() {
        if (editingExpiry || sharing) return
        if (showingImages) {
            gallery?.activateSelection()
            return
        }
        const index = navigationActive ? Math.max(0, choices.currentIndex) : 0
        if (index < results.length) {
            nativePanel.pasteClipboard(request, revision, sourceIndex(index))
            close()
        }
    }

    objectName: "clipboard-picker"
    edge: Qt.RightEdge
    dragMargin: 0
    width: Math.max(0, (searching || showingImages) ? Math.min(1100, parent.width) : Math.min(380, parent.width * 0.85))
    height: parent.height
    popupType: Controls.Popup.Item
    focus: false
    modal: true
    closePolicy: Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutside
    onClosed: {
        nativePanel.closeClipboard(request)
        searching = false
        showingImages = false
        hasImages = false
        debounce.stop()
        previews = []
        revision = 0
        pinnedCount = 0
        available = false
        canClear = false
        navigationActive = false
        loading = true
    }

    contentItem: ColumnLayout {
        spacing: 0
        Loader {
            id: shareLoader
            active: picker.sharing
            visible: active
            Layout.fillWidth: true
            Layout.fillHeight: true
            sourceComponent: ClipboardShare { picker: shareLoader.pickerRoot }
            readonly property var pickerRoot: picker
        }
        RowLayout {
            visible: !picker.sharing
            Layout.fillWidth: true
            spacing: 0
            Controls.ToolButton {
                objectName: "close-clipboard"
                icon.name: "window-close"
                icon.source: "icons/close.svg"
                Accessible.name: qsTr("Close clipboard")
                focusPolicy: Qt.NoFocus
                onClicked: picker.close()
            }
            Controls.Label {
                objectName: "clipboard-query"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                text: picker.showingImages ? qsTr("Clipboard images") : picker.searching ? picker.query || qsTr("Search clipboard…") : qsTr("Clipboard")
                textFormat: Text.PlainText
                font.bold: !picker.searching
                elide: Text.ElideLeft
                opacity: picker.searching && !picker.query ? 0.65 : 1
            }
            Controls.ToolButton {
                objectName: "clipboard-reset"
                visible: picker.filtering
                icon.name: "edit-clear-locationbar-ltr"
                icon.source: "icons/backspace.svg"
                focusPolicy: Qt.NoFocus
                Accessible.name: qsTr("Clear search")
                onClicked: picker.query = ""
            }
            Controls.ToolButton {
                objectName: "clipboard-images"
                visible: picker.hasImages && !picker.searching && !picker.editingExpiry
                icon.name: picker.showingImages ? "arrow-left" : "folder-pictures"
                icon.source: picker.showingImages ? "icons/arrow-left.svg" : "icons/images.svg"
                Accessible.name: picker.showingImages ? qsTr("Back") : qsTr("Clipboard images")
                focusPolicy: Qt.NoFocus
                onClicked: picker.toggleImages()
            }
            Controls.ToolButton {
                objectName: "clipboard-search"
                visible: !picker.showingImages && !picker.editingExpiry
                icon.name: picker.searching ? "arrow-left" : "edit-find"
                icon.source: picker.searching ? "icons/arrow-left.svg" : "icons/find.svg"
                enabled: picker.searching || picker.previews.length > 0
                Accessible.name: picker.searching ? qsTr("Back to history") : qsTr("Search clipboard")
                focusPolicy: Qt.NoFocus
                onClicked: picker.searching = !picker.searching
            }
        }

        Loader {
            id: galleryLoader
            active: picker.showingImages
            visible: active
            Layout.fillWidth: true
            Layout.fillHeight: true
            sourceComponent: ClipboardGallery {}
        }
        Loader {
            active: picker.editingExpiry
            visible: active
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 0
            sourceComponent: ColumnLayout {
                Controls.Label {
                    Layout.fillWidth: true
                    text: qsTr("Clear all KDE clipboard history after the last change. Keyboard pins are kept.")
                    wrapMode: Text.WordWrap
                }
                RowLayout {
                    Layout.fillWidth: true
                    spacing: Kirigami.Units.smallSpacing
                    Repeater {
                        model: [0, 1, 5, 15, 60]
                        delegate: Controls.Button {
                            required property int modelData
                            objectName: "clipboard-expiry-" + modelData
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            leftPadding: 2
                            rightPadding: 2
                            focusPolicy: Qt.NoFocus
                            highlighted: modelData === picker.expiryMinutes
                            text: picker.durationText(modelData)
                            onClicked: {
                                picker.expirySelected(modelData)
                                picker.editingExpiry = false
                            }
                        }
                    }
                }
            }
        }
        GridLayout {
            visible: !picker.showingImages && !picker.editingExpiry && !picker.sharing
            Layout.fillWidth: true
            Layout.fillHeight: true
            columns: picker.narrow ? 1 : 2
            rowSpacing: Kirigami.Units.smallSpacing
            columnSpacing: Kirigami.Units.mediumSpacing
            Loader {
                active: picker.searching
                visible: active
                Layout.row: picker.narrow ? 1 : 0
                Layout.column: 0
                Layout.fillHeight: true
                Layout.fillWidth: true
                Layout.minimumHeight: 0
                Layout.minimumWidth: 0
                sourceComponent: ClipboardKeys {
                    sourceKeys: picker.layoutKeys
                    keyLayout: picker.keyLayout
                    localeName: picker.localeName
                    onAppend: text => {
                        if (Array.from(picker.query).length < 64)
                            picker.query += text
                    }
                    onErase: picker.query = Array.from(picker.query).slice(0, -1).join("")
                }
            }
            Item {
                Layout.row: 0
                Layout.column: picker.searching && !picker.narrow ? 1 : 0
                Layout.fillWidth: !picker.searching || picker.narrow
                Layout.preferredWidth: Math.min(330, picker.width * 0.39)
                Layout.fillHeight: !picker.searching || !picker.narrow
                Layout.preferredHeight: Math.max(42, Math.floor(picker.height * 0.35 / 42) * 42)
                Controls.Label {
                    anchors.centerIn: parent
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                    visible: !picker.results.length
                    text: picker.loading ? qsTr("Loading clipboard…")
                        : picker.filtering ? (picker.pending ? "" : qsTr("No results"))
                        : picker.hasImages ? qsTr("Tap the image icon to open images")
                        : picker.available ? qsTr("Clipboard is empty") : qsTr("Clipboard unavailable")
                }
                ListView {
                    id: choices
                    objectName: "clipboard-results"
                    anchors.fill: parent
                    clip: true
                    model: picker.results
                    Controls.ScrollBar.vertical: Controls.ScrollBar {}
                    delegate: RowLayout {
                        id: row
                        required property string modelData
                        required property int index
                        readonly property int sourceRow: picker.sourceIndex(index)
                        readonly property bool pinned: sourceRow < picker.pinnedCount
                        readonly property var swatch: picker.colorInfo(picker.previews[sourceRow] ?? "")
                        width: choices.width
                        height: 42
                        spacing: 0
                        Controls.ItemDelegate {
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            Layout.fillHeight: true
                            topPadding: 0
                            bottomPadding: 0
                            focusPolicy: Qt.NoFocus
                            highlighted: picker.navigationActive && row.ListView.isCurrentItem
                            objectName: "keyboard-clipboard-entry-" + row.sourceRow
                            Accessible.name: row.swatch ? row.swatch.hex + " " + row.swatch.rgb : row.modelData
                            contentItem: RowLayout {
                                spacing: Kirigami.Units.mediumSpacing
                                Rectangle {
                                    visible: !!row.swatch
                                    implicitHeight: 26
                                    implicitWidth: 26
                                    radius: Math.min(6, Kirigami.Units.cornerRadius)
                                    color: row.swatch?.hex ?? "transparent"
                                    border.width: 1
                                    border.color: Qt.alpha(Kirigami.Theme.textColor, 0.35)
                                }
                                Controls.Label {
                                    Layout.fillWidth: true
                                    Layout.minimumWidth: 0
                                    text: row.swatch ? row.swatch.hex + "\n" + row.swatch.rgb : row.modelData
                                    font.pixelSize: Math.min(row.swatch ? 13 : 16, Kirigami.Theme.defaultFont.pixelSize)
                                    maximumLineCount: row.swatch ? 2 : 1
                                    textFormat: Text.PlainText
                                    elide: Text.ElideRight
                                    verticalAlignment: Text.AlignVCenter
                                }
                            }
                            onClicked: {
                                picker.nativePanel.pasteClipboard(picker.request, picker.revision, row.sourceRow)
                                picker.close()
                            }
                        }
                        Controls.ToolButton {
                            Layout.preferredWidth: 42
                            Layout.fillHeight: true
                            objectName: "keyboard-clipboard-share-" + row.sourceRow
                            enabled: !picker.pending && picker.opened
                            icon.name: "document-share"
                            icon.source: "icons/share.svg"
                            Accessible.name: qsTr("Share via KDE Connect")
                            focusPolicy: Qt.NoFocus
                            onClicked: {
                                const source = row.sourceRow
                                picker.navigationActive = false
                                picker.sharing = true
                                shareLoader.item.refresh(source)
                            }
                        }
                        Controls.ToolButton {
                            Layout.preferredWidth: 42
                            Layout.fillHeight: true
                            objectName: "keyboard-clipboard-pin-" + row.sourceRow
                            enabled: row.pinned || picker.pinnedCount < 20
                            icon.name: row.pinned ? "window-unpin" : "window-pin"
                            icon.source: row.pinned ? "icons/pinned.svg" : "icons/pin.svg"
                            Accessible.name: row.pinned ? qsTr("Unpin") : qsTr("Dock")
                            focusPolicy: Qt.NoFocus
                            onClicked: picker.nativePanel.pinClipboard(picker.request, picker.revision, row.sourceRow)
                        }
                    }
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            visible: !picker.searching && !picker.showingImages && !picker.sharing
            enabled: picker.available || picker.expiryMinutes > 0
            Controls.ToolButton {
                objectName: "clipboard-expiry"
                Layout.preferredHeight: 34
                Layout.minimumWidth: 0
                Layout.fillWidth: true
                text: picker.editingExpiry ? qsTr("Back") : qsTr("Auto-clear · %1").arg(picker.durationText(picker.expiryMinutes))
                focusPolicy: Qt.NoFocus
                onClicked: {
                    picker.navigationActive = false
                    picker.editingExpiry = !picker.editingExpiry
                }
            }
            Controls.ToolButton {
                objectName: "keyboard-clipboard-clear"
                Layout.preferredHeight: 34
                visible: !picker.editingExpiry
                enabled: picker.canClear
                text: qsTr("Clear history")
                focusPolicy: Qt.NoFocus
                onClicked: picker.nativePanel.clearClipboardHistory(picker.request, picker.revision)
            }
        }
    }
}
