// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n
import org.kde.plasma.components as PC
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasmoid
import org.uke.QuickControls

PlasmoidItem {
    id: root
    property bool casting: false
    property bool changing: false
    hideOnWindowDeactivate: !changing
    Plasmoid.icon: "view-media-equalizer-symbolic"
    Plasmoid.status: PlasmaCore.Types.ActiveStatus
    toolTipMainText: Plasmoid.title
    KLocalizedQmlContext { id: tr; translationDomain: "plasma_applet_org.senemos.uke.controls" }
    toolTipSubText: tr.i18n("Charging, flashlight, display and USB")

    compactRepresentation: PC.ToolButton {
        icon.name: Plasmoid.icon
        Accessible.name: root.toolTipMainText
        onClicked: root.expanded = !root.expanded
    }

    fullRepresentation: Loader {
        Layout.minimumWidth: Kirigami.Units.gridUnit * 15
        Layout.preferredWidth: Kirigami.Units.gridUnit * 21
        Layout.minimumHeight: Kirigami.Units.gridUnit * 12
        Layout.preferredHeight: Kirigami.Units.gridUnit * 37
        active: root.casting || root.changing || (visible && (root.expanded || !root.compactRepresentationItem?.visible))
        sourceComponent: QuickPanel {
            onPendingChanged: root.changing = pending || choosingFile
            onChoosingFileChanged: root.changing = pending || choosingFile
            control: QuickControls {
                onCastChanged: root.casting = cast.sharing
            }
        }
    }
}
