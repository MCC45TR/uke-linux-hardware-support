// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Uke

TestCase {
    name: "PressureTask"
    when: windowShown
    width: 420
    height: 830
    visible: true

    function i18n(message) { return message }
    QtObject {
        id: task
        property bool available: true
        property bool busy: false
        property bool stopping: false
        property string status: ""
        property string details: ""
        function cancel() { stopping = true }
    }
    QtObject {
        id: settings
        property var pressureTask: task
        property var request: null
        function localPath(url) { return url.toString().replace(/^file:\/\//, "") }
        function startPressureTask(program, args, directory, pid, cpu) {
            request = {program, args, directory, pid, cpu}
        }
    }
    Uke.PressureTaskPanel {
        id: panel
        width: parent.width
        settings: settings
        readOnly: false
    }

    function test_launchOptionsAndStop() {
        const exe = findChild(panel, "psiExecutable")
        const args = findChild(panel, "psiArguments")
        const directory = findChild(panel, "psiWorkingDirectory")
        const pid = findChild(panel, "psiForegroundPid")
        const cpu = findChild(panel, "psiForegroundCpu")
        const start = findChild(panel, "startPressureTask")
        const stop = findChild(panel, "stopPressureTask")
        const details = findChild(panel, "pressureTaskDetails")

        verify(!start.enabled)
        exe.text = "/usr/bin/tool"
        args.text = "an argument\n--flag"
        directory.text = "/shared folder"
        verify(!cpu.visible)
        verify(start.enabled)
        start.clicked()
        compare(settings.request, {program: exe.text, args: args.text, directory: directory.text, pid: "", cpu: false})
        pid.text = "0"
        verify(!start.enabled)
        pid.text = "456"
        verify(cpu.visible && cpu.enabled)
        cpu.checked = true
        start.clicked()
        compare(settings.request, {program: exe.text, args: args.text, directory: directory.text, pid: "456", cpu: true})
        pid.text = ""
        start.clicked()
        verify(!settings.request.cpu)
        task.busy = true
        verify(!start.enabled && stop.visible && stop.enabled)
        stop.clicked()
        verify(!stop.enabled)
        task.details = "pressure <i>reduced</i>"
        verify(details.visible)
        compare(details.textFormat, Text.PlainText)
        task.busy = false
        panel.readOnly = true
        verify(!start.enabled && !stop.visible)
        panel.readOnly = false
        task.available = false
        verify(!start.enabled)
    }
}
