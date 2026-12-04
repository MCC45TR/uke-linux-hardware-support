// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Uke

TestCase {
    name: "ShaderRetention"
    when: windowShown
    width: 640
    height: 850
    visible: true

    function i18n(text, ...args) {
        for (let index = 0; index < args.length; ++index)
            text = text.replace("%" + (index + 1), args[index])
        return text
    }
    QtObject {
        id: model
        property var shaderShortcut: ({busy: false})
        property var shaderRetention: ({})
        property var requests: []
        function requestShaderRetention(profile, keep, apply) {
            requests = requests.concat([[profile, keep, apply]])
            shaderRetention = {profile, keep, canApply: !apply, message: "Retention result"}
        }
    }
    Uke.ShaderShortcutPanel {
        id: panel
        settings: model
        readOnly: false
        width: 620
    }

    function test_previewAndConfirm() {
        const profile = findChild(panel, "shaderProfile")
        const retain = findChild(panel, "shaderRetentionCount")
        const preview = findChild(panel, "shaderRetentionPreview")
        const review = findChild(panel, "shaderRetentionReview")
        verify(!preview.enabled)
        profile.text = "vulkan-test"
        retain.value = 1
        preview.clicked()
        compare(model.requests[0], ["vulkan-test", 1, false])
        verify(review.visible)

        retain.value = 2
        verify(!review.visible)
        retain.value = 1
        review.clicked()
        const dialog = panel.confirmation
        tryCompare(dialog, "visible", true)
        const accept = findChild(dialog, "shaderRetentionConfirm")
        verify(accept.enabled)
        dialog.reject()
        compare(model.requests.length, 1)

        review.clicked()
        tryCompare(dialog, "visible", true)
        accept.clicked()
        compare(model.requests[1], ["vulkan-test", 1, true])
        verify(!review.visible)
    }
}
