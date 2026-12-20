// SPDX-License-Identifier: GPL-2.0-or-later
pragma ComponentBehavior: Bound
import QtQuick
import org.kde.kirigami as Kirigami
import org.kde.plasma.extras as PlasmaExtras

// Grid and Overview share an effect. The built-in editor is transparent
// and read-only in Grid. Hand the tap to that editor once it becomes live.
Loader {
    id: entry
    required property Item sceneRoot
    required property Item editor
    required property var bridge
    property bool pending: false
    active: !!sceneRoot && !!editor && sceneRoot.gridVal === 1 && editor.readOnly
    visible: active
    x: Math.round(((parent?.width ?? width) - width) / 2)
    y: Kirigami.Units.largeSpacing
    width: editor?.width ?? 0
    height: editor?.height ?? 0
    onLoaded: bridge.gridOpened(entry)

    function openSearch() {
        if (!active || pending)
            return
        pending = true
        sceneRoot.effect.activate()
    }
    function focusSearch() {
        if (!pending || !editor || !sceneRoot || editor.readOnly)
            return
        pending = false
        if (sceneRoot.state !== "overview")
            return
        editor.forceActiveFocus(Qt.MouseFocusReason)
        bridge.gridFocused(entry)
    }
    Connections {
        target: entry.editor
        function onReadOnlyChanged() {
            if (entry.pending)
                Qt.callLater(entry.focusSearch)
        }
    }

    sourceComponent: PlasmaExtras.SearchField {
        readOnly: true
        focusPolicy: Qt.NoFocus
        placeholderText: entry.editor?.placeholderText ?? ""
        MouseArea {
            anchors.fill: parent
            cursorShape: Qt.IBeamCursor
            onClicked: entry.openSearch()
        }
    }
}
