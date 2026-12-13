// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Uke

TestCase {
    name: "CpuBoostShortcut"
    when: windowShown
    width: 640
    height: 660
    visible: true

    function i18n(text) { return text }

    QtObject {
        id: model
        property var cpuBoostShortcut: ({busy: false})
        property var requests: []
        function updateCpuBoostShortcut(executable, minimum, duration, remove) {
            requests = requests.concat([[executable, minimum, duration, remove]])
        }
    }

    Uke.CpuBoostShortcutPanel {
        id: panel
        settings: model
        readOnly: false
        width: 600
    }

    function test_launchProfileActions() {
        const executable = findChild(panel, "cpuBoostExecutable")
        const minimum = findChild(panel, "cpuBoostMinimum")
        const duration = findChild(panel, "cpuBoostDuration")
        const create = findChild(panel, "createCpuBoostShortcut")
        const remove = findChild(panel, "removeCpuBoostShortcut")

        verify(!create.enabled)
        verify(!remove.enabled)
        executable.text = "/home/user/My App"
        verify(create.enabled)
        compare([minimum.from, minimum.to, duration.from, duration.to], [5, 40, 100, 5000])
        minimum.value = 25
        duration.value = 2200
        create.clicked()
        compare(model.requests[0], [executable.text, 25, 2200, false])

        model.cpuBoostShortcut = ({busy: true})
        verify(!create.enabled)
        verify(!remove.enabled)
        model.cpuBoostShortcut = ({busy: false})
        panel.width = 315
        verify(remove.enabled)
        remove.clicked()
        compare(model.requests[1], [executable.text, 25, 2200, true])
        panel.readOnly = true
        verify(!create.enabled)
        verify(!remove.enabled)
    }
}
