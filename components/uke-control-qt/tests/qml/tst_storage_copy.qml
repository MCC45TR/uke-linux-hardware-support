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
        property bool archiving: false
        function localPath(url) { return url.toString().substring(7) }
        function startStorageCopy(source, destination, level) {
            archiving = false
            request = { source: source, destination: destination, level: level }
            storageCopy = { busy: true }
        }
        function startStorageArchive(source, destination, level) {
            archiving = true
            request = { source: source, destination: destination, level: level }
            storageCopy = { busy: true }
        }
        function cancelStorageCopy() {
            canceled = true
            storageCopy = { message: archiving ? "Archive canceled." : "Copy canceled." }
        }
    }
    Uke.StorageCopyPanel {
        id: panel
        settings: model
        readOnly: false
        width: parent.width
    }

    function init() {
        panel.readOnly = false
        panel.width = width
        model.request = null
        model.canceled = false
        model.archiving = false
        model.storageCopy = ({})
        findChild(panel, "storageCopyOperation").currentIndex = 0
        findChild(panel, "storageCopySource").text = ""
        findChild(panel, "storageCopyDestination").text = ""
        findChild(panel, "storageCopyLimit").currentIndex = 1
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

    function test_archiveUsesFolderPickerAndSharedBudget_data() {
        return [{tag: "compact", panelWidth: 320}, {tag: "wide", panelWidth: 660}]
    }

    function test_archiveUsesFolderPickerAndSharedBudget(data) {
        const operation = findChild(panel, "storageCopyOperation")
        const source = findChild(panel, "storageCopySource")
        const destination = findChild(panel, "storageCopyDestination")
        const folderPicker = findChild(panel, "storageCopyFolderPicker")
        const destinationPicker = findChild(panel, "storageCopyDestinationPicker")
        const start = findChild(panel, "startStorageCopy")
        const cancel = findChild(panel, "cancelStorageCopy")
        const limit = findChild(panel, "storageCopyLimit")
        const feedback = findChild(panel, "storageCopyStatus")
        panel.width = data.panelWidth
        compare(destinationPicker.defaultSuffix, "")
        operation.currentIndex = 1
        compare(source.label, "Source folder")
        compare(folderPicker.title, "Choose the source folder")
        compare(destination.label, "Destination archive")
        compare(destinationPicker.defaultSuffix, "tar")
        compare(start.text, "Archive folder")
        tryVerify(() => start.width > 0 && start.width <= panel.width)
        verify(!start.enabled)
        source.text = "/local/folder with spaces"
        destination.text = "/local/backup.tar"
        limit.currentIndex = 2
        verify(start.enabled)
        start.clicked()
        verify(model.archiving)
        compare(model.request, { source: source.text, destination: destination.text, level: 2 })
        verify(cancel.visible && !operation.enabled && !limit.enabled)
        compare(cancel.text, "Cancel archive")
        cancel.clicked()
        compare(feedback.text, "Archive canceled.")
        panel.readOnly = true
        verify(!operation.enabled && !start.enabled && !cancel.visible)
    }
}
