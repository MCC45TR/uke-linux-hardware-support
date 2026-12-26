// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard

ColumnLayout {
    id: links
    required property var appWindow
    required property var entries
    property string heading: ""
    property bool showPath: false
    property string prefix: "topic_"
    signal activated(var button)
    visible: entries.length > 0
    spacing: Kirigami.Units.smallSpacing
    Layout.fillWidth: true
    Layout.minimumWidth: 0
    Kirigami.Heading {
        visible: text.length > 0
        Layout.fillWidth: true
        level: 3
        text: links.heading
        wrapMode: Text.Wrap
    }
    FormCard.FormCard {
        maximumWidth: Number.POSITIVE_INFINITY
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        Repeater {
            model: links.entries
            delegate: FormCard.FormButtonDelegate {
                required property var modelData
                objectName: links.prefix + modelData.key
                text: modelData.title
                description: {
                    if (links.showPath) return modelData.path
                    if (modelData.id === "waydroid") {
                        const state = backend.waydroid.state || {}
                        if (state.ready && state.kernel_ready)
                            return i18n("Open Android applications with Waydroid.")
                    }
                    return modelData.description
                }
                icon.name: themeIcons.names[modelData.icon] || modelData.icon
                Accessible.name: text
                Accessible.description: description
                enabled: !modelData.id.startsWith("kcm_") || !(backend.readOnly || backend.simulation)
                Keys.onReturnPressed: if (enabled) clicked()
                Keys.onEnterPressed: if (enabled) clicked()
                onClicked: {
                    links.activated(this)
                    links.appWindow.openDestination(modelData)
                }
            }
        }
    }
}
