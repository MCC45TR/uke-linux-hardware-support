// SPDX-License-Identifier: MIT
import QtQuick
import org.kde.plasma.plasmoid

WallpaperItem {
    // Keep a usable background even if the optional native module cannot load.
    Rectangle {
        anchors.fill: parent
        color: "#19222c"
    }
    Loader {
        anchors.fill: parent
        source: "Light.qml"
    }
}
