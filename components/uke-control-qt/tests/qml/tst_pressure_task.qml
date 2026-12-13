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
        property bool ioBudgetAvailable: true
        property bool busy: false
        property bool stopping: false
        property string status: ""
        property string details: ""
        property bool windowPickingAvailable: true
        property bool pickingWindow: false
        property string windowSelectionStatus: ""
        property string keptPid: ""
        signal foregroundWindowPicked(string pid)
        function forgetForegroundWindowUnless(pid) { keptPid = pid }
        function cancel() { stopping = true }
    }
    QtObject {
        id: settings
        property var pressureTask: task
        property var request: null
        function pickPressureForegroundWindow() {
            task.pickingWindow = true
            task.windowSelectionStatus = "Selecting…"
        }
        function localPath(url) { return url.toString().replace(/^file:\/\//, "") }
        function startPressureTask(program, args, directory, pid, cpu) {
            request = {program, args, directory, pid, cpu}
        }
        function startIoBudgetTask(program, args, directory, budgetDirectory, level) {
            request = {program, args, directory, budgetDirectory, level}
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
        task.ioBudgetAvailable = false
        verify(!start.enabled)
        task.available = true
        task.ioBudgetAvailable = true
    }

    function test_selectedStorageDeviceAndLimits() {
        const exe = findChild(panel, "psiExecutable")
        const args = findChild(panel, "psiArguments")
        const directory = findChild(panel, "psiWorkingDirectory")
        const pid = findChild(panel, "psiForegroundPid")
        const disk = findChild(panel, "useStorageIoBudget")
        const budget = findChild(panel, "storageTaskBudgetFolder")
        const limit = findChild(panel, "storageTaskIoLimit")
        const start = findChild(panel, "startPressureTask")

        task.stopping = false
        exe.text = "/usr/bin/tool"
        args.text = "a literal argument\n--flag"
        directory.text = "/work build"
        pid.text = "0"
        verify(!budget.visible && !start.enabled)
        disk.checked = true
        verify(budget.visible && limit.visible && !pid.visible)
        budget.text = "relative"
        verify(!start.enabled)
        budget.text = "/mnt/external disk"
        limit.currentIndex = 0
        verify(start.enabled)
        start.clicked()
        compare(settings.request, {program: exe.text, args: args.text, directory: directory.text,
                                   budgetDirectory: budget.text, level: 0})
        budget.text = ""
        start.clicked()
        compare(settings.request.budgetDirectory, "")
        panel.readOnly = true
        verify(!disk.enabled && !start.enabled)
        panel.readOnly = false
        task.available = false
        disk.checked = false
        verify(!disk.visible && budget.visible && start.enabled)
        task.available = true
        pid.text = ""
    }

    function test_chooseForegroundWindow() {
        const exe = findChild(panel, "psiExecutable")
        const pid = findChild(panel, "psiForegroundPid")
        const pick = findChild(panel, "pickPressureForegroundWindow")
        const start = findChild(panel, "startPressureTask")
        const status = findChild(panel, "pressureWindowSelectionStatus")

        exe.text = "/usr/bin/tool"
        pid.text = "456"
        verify(pick.visible && pick.enabled && start.enabled)
        pick.clicked()
        verify(!pick.enabled && !start.enabled && status.visible)
        task.pickingWindow = false
        task.windowSelectionStatus = "Canceled."
        compare(pid.text, "456")

        pick.clicked()
        task.foregroundWindowPicked("6192")
        task.pickingWindow = false
        task.windowSelectionStatus = ""
        compare(pid.text, "6192")
        verify(!status.visible)
        start.clicked()
        compare(settings.request.pid, "6192")
        pid.text = ""
        compare(task.keptPid, "")
        panel.readOnly = true
        verify(!pick.visible && !start.enabled)
        panel.readOnly = false
        exe.text = ""
    }
}
