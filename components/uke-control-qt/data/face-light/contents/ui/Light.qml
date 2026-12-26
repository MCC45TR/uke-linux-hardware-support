// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Window
import org.uke.FaceLight 1.0

Item {
    id: root
    FaceLight {
        id: light
        internal: root.Window.window !== null && root.Screen.name === "DSI-1"
    }
    Loader {
        anchors.fill: parent
        Component.onCompleted: {
            if (light.background.length > 0)
                setSource("file:///usr/share/plasma/wallpapers/" + light.background + "/contents/ui/main.qml",
                          {configuration: light.properties, pluginName: light.background})
        }
    }
    Item {
        anchors.fill: parent
        visible: opacity > 0
        opacity: light.level === 2 ? 1 : light.level === 1 ? 0.66 : 0
        Behavior on opacity { NumberAnimation { duration: 160 } }

        Repeater {
            model: 4
            Rectangle {
                required property int index
                readonly property bool side: index < 2
                readonly property real span: Math.min(root.width, root.height) * 0.21
                width: side ? span : root.width
                height: side ? root.height : span
                x: index === 1 ? root.width - width : 0
                y: index === 3 ? root.height - height : 0
                rotation: index % 2 ? 180 : 0
                gradient: Gradient {
                    orientation: side ? Gradient.Horizontal : Gradient.Vertical
                    GradientStop { position: 0; color: "#fff5e7" }
                    GradientStop { position: 0.38; color: "#eafff5e7" }
                    GradientStop { position: 1; color: "#00fff5e7" }
                }
            }
        }
    }
}
