// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Uke

TestCase {
    name: "FexShortcut"
    when: windowShown
    width: 420
    height: 900
    visible: true

    function i18n(message) { return message }

    QtObject {
        id: settings
        property bool fexAvailable: true
        property bool fexVulkanAvailable: true
        property var fexShortcut: ({})
        property var lastRequest: null
        function localPath(file) { return file.toString() }
        function addFexShortcut(name, application, args, directory, vulkan, terminal) {
            lastRequest = { name, application, args, directory, vulkan, terminal }
        }
    }
    Uke.FexShortcutPanel {
        id: panel
        width: parent.width
        settings: settings
        readOnly: false
    }

    function test_create_data() {
        return [{tag: "compact", width: 360}, {tag: "wide", width: 680}]
    }

    function test_create(data) {
        panel.width = data.width
        panel.readOnly = false
        settings.fexShortcut = {}
        settings.fexAvailable = true
        settings.fexVulkanAvailable = true
        settings.lastRequest = null
        const name = findChild(panel, "fexLauncherName")
        const application = findChild(panel, "fexApplicationPath")
        const args = findChild(panel, "fexApplicationArguments")
        const directory = findChild(panel, "fexWorkingDirectory")
        const graphics = findChild(panel, "fexGraphicsMode")
        const terminal = findChild(panel, "fexTerminal")
        const create = findChild(panel, "createFexLauncher")
        const result = findChild(panel, "fexLauncherResult")
        name.text = ""
        application.text = ""
        directory.text = ""
        graphics.currentIndex = 0
        terminal.checked = false
        verify(!create.enabled)

        name.text = "X86 program"
        application.text = "relative/program"
        verify(!create.enabled)
        application.text = "/usr/bin/program"
        args.text = "argument with spaces\n--some-value=100%"
        directory.text = "/shared data"
        verify(create.enabled)
        create.clicked()
        compare(settings.lastRequest, {name: name.text, application: application.text,
                                       args: args.text, directory: directory.text, vulkan: false, terminal: false})
        graphics.currentIndex = 1
        terminal.checked = true
        create.clicked()
        verify(settings.lastRequest.vulkan && settings.lastRequest.terminal)
        settings.fexShortcut = {busy: true}
        verify(!create.enabled)
        settings.fexShortcut = {message: "Launcher added"}
        compare(result.text, "Launcher added")
        panel.readOnly = true
        verify(!create.enabled)
        panel.readOnly = false
        settings.fexAvailable = false
        verify(!create.enabled)
        settings.fexAvailable = true
        settings.fexVulkanAvailable = false
        verify(!graphics.enabled)
        create.clicked()
        verify(!settings.lastRequest.vulkan)
    }
}
