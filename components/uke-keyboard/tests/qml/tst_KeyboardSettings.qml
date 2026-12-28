import QtQuick
import QtTest
import "../../qml" as Keyboard

Item {
    QtObject {
        id: store
        property var appearance: ({})
        property var desktop: ({})
        property int writes: 0
        property bool writable: true
        property bool supportsGrip: false
        property int invitations: 0
        signal activated(string name)
        signal requestFailed()
        signal panelState(bool available, bool active, int light, bool failed, int mask, int rate, bool speaker)
        function read(pc) { return pc ? desktop : appearance }
        function refresh() {}
        function requestStatic() { invitations++ }
        function save(pc, values) {
            if (!writable) return false
            writes++
            if (pc) desktop = Object.assign({}, desktop, values)
            else appearance = Object.assign({}, appearance, values)
            return true
        }
    }
    Keyboard.KeyboardSettings { id: window; backend: store }
    TestCase {
        name: "KeyboardSettings"
        when: windowShown
        function part(id) {
            const item = findChild(window.contentItem, id)
            verify(!!item, id)
            return item
        }
        function init() {
            window.width = 900
            window.height = 750
            store.writable = true
            store.supportsGrip = false
            store.appearance = {}
            store.desktop = {}
            store.writes = 0
            store.activated("typing")
            store.panelState(false, false, 0, false, 0, 0, false)
            waitForRendering(window.contentItem)
        }
        function test_reopen() {
            window.hide()
            store.activated("desktop")
            tryCompare(window, "visible", true)
            compare(window.page, "desktop")
            window.showMinimized()
            store.activated("display")
            tryCompare(window, "visibility", Window.Windowed)
            compare(window.page, "display")
            compare(store.writes, 0)
        }
        function test_typing() {
            const tab = part("keyboard-setting-showTab")
            verify(!tab.checked)
            compare(store.writes, 0)
            mouseClick(tab)
            compare(store.appearance.showTab, true)
            compare(store.writes, 1)
            store.appearance = {showTab: "false"}
            window.refresh()
            tryCompare(tab, "checked", false)
            compare(store.writes, 1)
            mouseClick(part("keyboard-setting-showWordSuggestions"))
            compare(store.appearance.showWordSuggestions, true)
            compare(store.writes, 2)
            store.writable = false
            mouseClick(tab)
            tryCompare(tab, "checked", false)
            verify(part("save-error").visible)
        }
        function test_grip_preferences() {
            const dynamic = part("keyboard-setting-touchCorrection")
            const sensor = part("keyboard-setting-sarGrip")
            verify(dynamic.checked && !sensor.visible)
            store.supportsGrip = true
            verify(sensor.visible && sensor.enabled && sensor.checked)
            sensor.click()
            compare(store.appearance.sarGrip, false)
            dynamic.click()
            verify(!sensor.enabled)
            compare(store.appearance.touchCorrection, false)
            dynamic.click()
            verify(sensor.enabled && !sensor.checked)
            store.activated("typing")
            verify(!sensor.checked)
            compare(store.writes, 3)
        }
        function test_gesture_preferences() {
            const vertical = part("keyboard-setting-verticalSpaceCursor")
            const erase = part("keyboard-setting-swipeToErase")
            verify(!vertical.checked && erase.checked)
            vertical.click()
            erase.click()
            compare(store.appearance.verticalSpaceCursor, true)
            compare(store.appearance.swipeToErase, false)
            store.activated("display")
            store.activated("typing")
            verify(part("keyboard-setting-verticalSpaceCursor").checked)
            verify(!part("keyboard-setting-swipeToErase").checked)
            compare(store.writes, 2)
        }
        function test_narrow() {
            window.width = 320
            const combo = part("section-picker")
            tryCompare(combo, "visible", true)
            for (let index = 0; index < combo.count; ++index) {
                combo.activated(index)
                compare(window.section, index)
                waitForRendering(window.contentItem)
                const scroll = part("settings-scroll")
                verify(scroll.contentWidth <= scroll.availableWidth)
            }
            window.width = 900
            tryCompare(combo, "visible", false)
            mouseClick(part("section-display"))
            compare(window.page, "display")
        }
        function test_display() {
            store.appearance = {dockPercent: 70, floatPercent: 1, keyOpacity: 38}
            store.activated("display")
            const height = part("keyboard-setting-dockPercent-slider")
            compare([height.from, height.to, height.value], [20, 50, 50])
            compare(part("keyboard-setting-floatPercent-slider").value, 30)
            const opacity = part("keyboard-setting-keyOpacity-slider")
            compare([opacity.from, opacity.to, opacity.stepSize, opacity.value], [10, 100, 10, 40])
            compare(store.writes, 0)
            waitForRendering(height)
            mouseClick(height, height.width * 0.45, height.height / 2)
            tryCompare(store, "writes", 1)
            verify(store.appearance.dockPercent >= 30 && store.appearance.dockPercent <= 36)
        }
        function test_desktop() {
            store.activated("desktop")
            const fit = part("desktop-setting-fitSideControls")
            const sides = part("desktop-setting-sideControls")
            waitForRendering(fit)
            mouseClick(fit)
            compare([store.desktop.sideControls, store.desktop.fitSideControls], [true, true])
            mouseClick(sides)
            compare([store.desktop.sideControls, store.desktop.fitSideControls], [false, false])
            compare(store.writes, 2)
            store.activated("actions")
            part("action-choice").activated(7)
            compare(store.desktop.actionSlots.split("|")[0], "play-pause")
            part("action-reset").clicked()
            compare(store.desktop.actionSlots, "")
        }
        function test_static_controls() {
            store.activated("static")
            const auto = part("keyboard-setting-staticAutomatic")
            const brightness = part("keyboard-setting-staticBrightness-slider")
            const size = part("keyboard-setting-staticPercent-slider")
            const fonts = part("keyboard-setting-staticLetterSize")
            const refresh = part("keyboard-setting-staticRefresh")
            compare([size.from, size.to, size.value], [40, 70, 55])
            verify(!auto.visible && !brightness.visible)
            store.panelState(true, false, 0, false, 0, 0, false)
            part("enter-static-keyboard").clicked()
            compare(store.invitations, 1)
            store.panelState(false, true, 65, false, 15, 60, true)
            compare([brightness.from, brightness.to, brightness.value], [1, 100, 65])
            compare(refresh.count, 4)
            compare(refresh.currentIndex, 2)
            refresh.activated(1)
            compare(store.appearance.staticRefresh, 48)
            store.panelState(false, true, 65, false, 5, 48, true)
            compare(refresh.count, 2)
            compare(refresh.currentIndex, -1)
            refresh.activated(1)
            compare(store.appearance.staticRefresh, 60)
            store.panelState(false, true, 65, false, 0, 0, true)
            verify(!refresh.enabled)
            compare(fonts.count, 3)
            compare(fonts.currentIndex, 0)
            compare(part("keyboard-setting-staticTheme").count, 3)
            verify(auto.visible && auto.enabled)
            auto.click()
            verify(store.appearance.staticAutomatic && !brightness.enabled)
            auto.click()
            compare(store.appearance.staticBrightness, 65)
            verify(!store.appearance.staticAutomatic)
            store.panelState(false, false, 0, false, 0, 0, false)
            tryVerify(() => !brightness.visible && !auto.visible)
        }
    }
}
