import QtQuick

QtObject {
    required property string actionSlots
    signal saveAssignments(string names)

    readonly property var actions: [
        [113, qsTr("Mute"), "volume-mute"], [114, qsTr("Volume down"), "volume-down"],
        [115, qsTr("Volume up"), "volume-up"], [248, qsTr("Mute microphone"), "mic-mute"],
        [224, qsTr("Brightness down"), "brightness-down"], [225, qsTr("Brightness up"), "brightness-up"],
        [165, qsTr("Previous"), "previous"], [164, qsTr("Play or pause"), "play-pause"],
        [163, qsTr("Next"), "next"], [166, qsTr("Stop"), "stop"],
        [99, qsTr("Screenshot"), "capture"], [140, qsTr("Calculator"), "calculator"],
        [46, qsTr("Copy"), "copy"], [47, qsTr("Paste"), "paste"],
        [0, qsTr("Clipboard"), "clipboard"], [0, qsTr("Hidden"), "hidden"]
    ]
    // Saved names are stable across translations. Never accept file paths or
    // arbitrary event codes from the settings file.
    readonly property var defaults: actions.slice(0, 12).map(a => a[2]).concat(
        ["copy", "paste", "clipboard", "volume-up", "volume-mute", "volume-down"])
    readonly property var assignments: {
        const saved = actionSlots.split("|", defaults.length)
        return defaults.map((fallback, i) => {
            const name = saved[i]
            const found = actions.findIndex(a => a[2] === name)
            return found < 0 || (i < 12 && found >= 12) ? actions.find(a => a[2] === fallback) : actions[found]
        })
    }
    function assign(slot, choice) {
        if (!Number.isInteger(slot) || slot < 0 || slot >= defaults.length ||
            !Number.isInteger(choice) || choice < 0 || choice >= (slot < 12 ? 12 : actions.length))
            return
        const names = assignments.map(a => a[2])
        names[slot] = actions[choice][2]
        saveAssignments(names.join("|"))
    }
    function resetAssignments() {
        saveAssignments("")
    }
}
