// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Uke

TestCase {
    name: "ThpShortcut"
    when: windowShown
    width: 640
    height: 680
    visible: true

    function i18n(text) { return text }

    QtObject {
        id: model
        property var thpShortcut: ({busy: false})
        property var requests: []
        function updateThpShortcut(executable, policy, remove) {
            requests = requests.concat([[executable, policy, remove]])
        }
    }

    Uke.ThpShortcutPanel {
        id: panel
        settings: model
        readOnly: false
        width: 600
    }

    function test_profileActions() {
        const executable = findChild(panel, "thpExecutable")
        const mode = findChild(panel, "thpMode")
        const create = findChild(panel, "createThpShortcut")
        const remove = findChild(panel, "removeThpShortcut")
        verify(!create.enabled)
        verify(!remove.enabled)
        executable.text = "/home/user/My App"
        verify(create.enabled)
        create.clicked()
        compare(model.requests[0], [executable.text, "advised", false])
        mode.currentIndex = 1
        verify(remove.enabled)
        remove.clicked()
        compare(model.requests[1], [executable.text, "off", true])
        model.thpShortcut = ({busy: true})
        verify(!create.enabled)
        model.thpShortcut = ({busy: false})
        panel.readOnly = true
        verify(!create.enabled)
        verify(!remove.enabled)
    }
}
