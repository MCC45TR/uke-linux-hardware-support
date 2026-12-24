// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Uke
TestCase {
    name: "RootEncryption"
    when: windowShown
    width: 480
    height: 840
    visible: true
    function i18n(text, ...args) { return text }
    property var themeIcons: ({ names: {"security-high":"security-high"} })
    QtObject {
        id: status
        property bool busy: false
        property var linuxPartitions: []
        property var diskEncryption: ({supported:false, busy:false, result:"", setup:false})
    }
    Uke.StoragePartitions { id: panel; settings: status; width: parent.width }
    function test_selection() {
        const action = findChild(panel, "storageEncryption")
        verify(action && !action.enabled)
        status.linuxPartitions = [{device:"/dev/example", title:"Root", root:true, filesystem:"ext4"}]
        verify(!action.enabled)
        verify(!action.visible)
        panel.encryptionOnly = true
        status.diskEncryption = {supported:true, busy:false, result:"", setup:true}
        tryCompare(action, "visible", true)
        waitForPolish(panel)
        verify(!panel.encryption.visible)
        verify(!panel.offered)
        compare(action.text, "Encrypt")
        verify(action.enabled)
        status.linuxPartitions = [{device:"/dev/example", title:"Root", root:true, filesystem:"f2fs"}]
        verify(!action.enabled)
        status.linuxPartitions = [{device:"/dev/example", title:"Root", root:true, encrypted:true, filesystem:"LUKS"}]
        compare(action.text, "Decrypt")
        verify(action.enabled)
        status.linuxPartitions = [{device:"/dev/example", title:"Root", root:true, encrypted:true, stale:true}]
        verify(!action.enabled)
    }
}
