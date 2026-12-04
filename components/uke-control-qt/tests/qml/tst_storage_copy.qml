// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Uke

TestCase {
    name: "BackgroundFileCopy"
    when: windowShown
    width: 460
    height: 800
    visible: true

    function i18n(text) { return text }
    QtObject {
        id: model
        property var storageCopy: ({})
        property var request: null
        property bool canceled: false
        function localPath(url) { return url.toString().substring(7) }
        function startStorageCopy(source, destination, level) {
            request = { source: source, destination: destination, level: level }
            storageCopy = { busy: true }
        }
        function cancelStorageCopy() {
            canceled = true
            storageCopy = { message: "Copy canceled." }
        }
    }
    Uke.StorageCopyPanel {
        id: panel
        settings: model
        readOnly: false
        width: parent.width
    }

    function test_limitsStartCancelAndReadOnly() {
        const source = findChild(panel, "storageCopySource")
        const destination = findChild(panel, "storageCopyDestination")
        const start = findChild(panel, "startStorageCopy")
        const cancel = findChild(panel, "cancelStorageCopy")
        const limit = findChild(panel, "storageCopyLimit")
        const feedback = findChild(panel, "storageCopyStatus")
        verify(!start.enabled && !cancel.visible)
        source.text = "/local/source with spaces"
        destination.text = "relative"
        verify(!start.enabled)
        destination.text = "/local/destination"
        compare(limit.currentIndex, 1)
        limit.currentIndex = 0
        verify(start.enabled)
        start.clicked()
        compare(model.request, { source: source.text, destination: destination.text, level: 0 })
        verify(cancel.visible && !start.enabled && !destination.enabled)
        cancel.clicked()
        verify(model.canceled)
        compare(feedback.text, "Copy canceled.")
        panel.readOnly = true
        verify(!start.enabled && !source.enabled && !limit.enabled && !cancel.visible)
    }
}
