// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import "../../src/qml" as App

Item {
    function i18n(text) { return text }
    QtObject {
        id: stub
        function topics(area, query) {
            if (query) return query === "charge.mode" ? [{id: "charging"}] : []
            return ["charging", "display", "usb", "storage", "sensors", "kernel", "updates",
                    "memory", "manager-overview", "system-errors", "support", "profiles"].map(id =>
                        ({id, title: id, description: "", icon: "configure"}))
        }
        function nativeLinks(area) { return area === 2 ? [{id:"kcm_screenlocker",title:"Lock screen"}] : [] }
    }
    App.SettingsIndex { id: routes; settings: stub }
    TestCase {
        name: "SettingsNavigation"
        function test_layout() {
            compare(routes.categories.length, 11)
            compare(routes.groups.length, 3)
            compare(routes.search("").length, 4)
            compare(routes.search("  ")[0].key, "charging/limits")
            compare(routes.destination("kcm_screenlocker").area, 12)
            verify(!routes.destination("kcm_bluetooth"))
            compare(routes.destination("usb/external").area, 2)
            compare(routes.destination("usb/locked").area, 12)
            compare(routes.destination("storage/encryption").area, 12)
            compare(routes.destination("memory").area, 9)
            compare(routes.destination("local-ai").area, 11)
            compare(routes.destination("fex-apps").area, 11)
            compare(routes.destination("face-unlock").area, 12)
            compare(routes.destination("kernel").area, 6)
            compare(routes.destination("splash").area, 6)
            compare(routes.destination("diagnostics").area, 7)
            compare(routes.destination("recovery").area, 7)
            compare(routes.destination("system-errors").area, 7)
        }
        function test_search_data() {
            return [
                ["şarj limiti","charging/limits"], ["SARJ", "charging/limits"],
                ["İMLEÇ hızı","keyboard/touchpad"], ["klavye","keyboard"],
                ["kaldırınca uyandır","sensors/gestures"], ["MİRACAST","display/wireless"],
                ["DP","usb/external"], ["ıslak","display/touch"], ["ISLAK","display/touch"],
                ["Android uygulamaları","waydroid"], ["Android açılış","kernel/startup"],
                ["plymouth", "splash"], ["fastboot", "splash"],
                ["senemos","manager-overview"], ["slot","kernel"], ["LUKS","storage/encryption"],
                ["kilitliyken usb","usb/locked"], ["swap","memory"], ["charge.mode","charging"]
            ].map(pair => ({tag: pair[0], query:pair[0], key:pair[1]}))
        }
        function test_search(data) {
            compare(routes.search(data.query)[0]?.key, data.key)
        }
        function test_ambiguity() {
            const android = routes.search("android").map(row => row.key)
            verify(android.includes("kernel/startup") && android.includes("waydroid"))
            const usb = routes.search("usb").map(row => row.key)
            verify(usb.includes("usb") && usb.includes("usb/locked"))
            compare(usb.indexOf("usb/external"), usb.lastIndexOf("usb/external"))
            compare(routes.search("n0-such-page-987").length, 0)
        }
    }
}
