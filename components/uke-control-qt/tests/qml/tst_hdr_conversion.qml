// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Uke

TestCase {
    name: "HdrConversion"
    when: windowShown
    width: 420
    height: 720
    visible: true

    function i18n(text, ...args) {
        for (let i = 0; i < args.length; ++i)
            text = text.replace("%" + (i + 1), args[i])
        return text
    }

    QtObject {
        id: conversion
        property bool available: true
        property bool busy: false
        property bool stopping: false
        property string status: ""
        function cancel() { stopping = true }
    }
    QtObject {
        id: settings
        property var hdrConversion: conversion
        property var request: null
        function localPath(url) { return url.toString().replace(/^file:\/\//, "") }
        function convertHdrVideo(source, output, extension, bitrate) {
            request = { source: source.toString(), output: output.toString(), extension, bitrate }
        }
    }
    Uke.HdrConversionPanel {
        id: panel
        settings: settings
        readOnly: false
        width: parent.width
    }

    function init() {
        conversion.available = true
        conversion.busy = false
        conversion.stopping = false
        conversion.status = ""
        settings.request = null
        panel.readOnly = false
        panel.sourceFile = ""
        panel.formatIndex = 0
    }

    function test_videoAndOutputFormats() {
        const choose = findChild(panel, "chooseHdrSource")
        const sourcePicker = findChild(panel, "hdrSourcePicker")
        const save = findChild(panel, "saveSdrVideo")
        const outputPicker = findChild(panel, "hdrDestinationPicker")
        const format = findChild(panel, "hdrOutputFormat")
        const bitrate = findChild(panel, "hdrIrisBitrate")
        verify(!save.enabled)
        choose.clicked()
        tryCompare(sourcePicker, "visible", true)
        const source = Qt.resolvedUrl("tst_hdr_conversion.qml")
        sourcePicker.selectedFile = source
        sourcePicker.accepted()
        sourcePicker.close()
        verify(save.enabled)
        compare(outputPicker.defaultSuffix, "mkv")
        verify(!bitrate.visible)
        save.clicked()
        tryCompare(outputPicker, "visible", true)
        let output = Qt.resolvedUrl("software.mkv")
        outputPicker.selectedFile = output
        outputPicker.accepted()
        outputPicker.close()
        compare(settings.request, { source: source.toString(), output: output.toString(), extension: "mkv", bitrate: 0 })

        format.activated(1)
        compare(outputPicker.defaultSuffix, "webm")
        output = Qt.resolvedUrl("software.webm")
        outputPicker.selectedFile = output
        outputPicker.accepted()
        compare(settings.request, { source: source.toString(), output: output.toString(), extension: "webm", bitrate: 0 })

        format.activated(2)
        compare(outputPicker.defaultSuffix, "mkv")
        verify(bitrate.visible)
        compare(bitrate.value, 6000)
        bitrate.value = 4500
        output = Qt.resolvedUrl("hardware.mkv")
        outputPicker.selectedFile = output
        outputPicker.accepted()
        compare(settings.request, { source: source.toString(), output: output.toString(), extension: "mkv", bitrate: 4500 })
    }

    function test_activityCancelAndReadOnly() {
        const choose = findChild(panel, "chooseHdrSource")
        const save = findChild(panel, "saveSdrVideo")
        const outputPicker = findChild(panel, "hdrDestinationPicker")
        const cancel = findChild(panel, "cancelHdrConversion")
        const status = findChild(panel, "hdrConversionStatus")
        panel.sourceFile = Qt.resolvedUrl("input.mkv")
        outputPicker.selectedFile = Qt.resolvedUrl("output.mkv")
        conversion.busy = true
        verify(!choose.enabled && !save.enabled)
        verify(cancel.visible && cancel.enabled)
        outputPicker.accepted()
        compare(settings.request, null)
        cancel.clicked()
        verify(conversion.stopping)
        verify(!cancel.enabled)
        conversion.status = "A file named <b>sample</b>.mkv already exists"
        verify(status.visible)
        compare(status.textFormat, Text.PlainText)
        conversion.busy = false
        panel.readOnly = true
        verify(!choose.enabled && !save.enabled && !cancel.visible)
        outputPicker.accepted()
        compare(settings.request, null)
        panel.readOnly = false
        conversion.available = false
        verify(!choose.enabled && !save.enabled)
    }
}
