// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as Uke

TestCase {
    id: root
    name: "NotificationLight"
    when: windowShown
    width: 420
    height: 900
    visible: true

    function i18n(text) { return text }

    QtObject {
        id: model
        property bool busy: false
        property bool available: true
        property bool saving: false
        property int loads: 0
        property int previews: 0
        property var rule: ({ enabled: false, color: "accent", pattern: "blink", level: 4, seconds: 3 })
        property var notificationLed: ({available: available, camera: true, battery: true,
                                         error: "", rule: rule, ruleBusy: saving, testing: false})
        function loadLedRule() { loads++ }
        function saveLedRule(enabled, pattern, color, level, seconds) {
            rule = { enabled, pattern, color, level, seconds }
        }
        function previewLedRule() { previews++ }
        function stopLedPreview() {}
    }
    Uke.NotificationLedPanel {
        id: panel
        width: parent.width
        settings: model
        readOnly: false
    }

    function test_settings() {
        const toggle = findChild(panel, "notificationLightSwitch")
        const pattern = findChild(panel, "notificationPattern")
        const color = findChild(panel, "notificationColour")
        const preview = findChild(panel, "previewNotification")
        compare(model.loads, 1)
        verify(!toggle.checked && !pattern.visible)
        mouseClick(toggle)
        tryCompare(pattern, "visible", true)
        compare(pattern.currentIndex, 1)
        compare(color.currentIndex, 0)
        pattern.activated(2)
        color.activated(3)
        findChild(panel, "notificationBrightness").activated(5)
        findChild(panel, "notificationDuration").activated(4)
        compare(model.rule, {enabled: true, color: "#ffbe6f", pattern: "breathe", level: 6, seconds: 5})
        preview.clicked()
        compare(model.previews, 1)
        panel.readOnly = true
        verify(!toggle.enabled && !preview.enabled && !pattern.enabled)
        panel.readOnly = false
        model.saving = true
        verify(!toggle.enabled && !preview.enabled)
        model.saving = false
        model.available = false
        verify(toggle.enabled && !preview.enabled)
        mouseClick(toggle)
        tryCompare(pattern, "visible", false)
        verify(!toggle.enabled)
        compare(model.rule.pattern, "breathe")
        // Accessibility clients can change the checked state directly.
        model.available = true
        toggle.checked = true
        compare(model.rule.enabled, true)
        toggle.checked = false
        compare(model.rule.enabled, false)
    }
}
