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
        property var shaderFlatpaks: ({})
        property var flatpakRequests: []
        property var flatpakColdLaunch: ({})
        property var coldLaunchRequests: []
        property var shaderRetention: ({})
        property var requests: []
        function refreshShaderFlatpaks() {
            shaderFlatpaks = {busy: true}
        }
        function createFlatpakShaderShortcut(app, branch, mib, automatic) {
            flatpakRequests = flatpakRequests.concat([[app, branch, mib, automatic]])
        }
        function launchFlatpakWithFreshCache(app, branch, mib) {
            coldLaunchRequests = coldLaunchRequests.concat([[app, branch, mib]])
            flatpakColdLaunch = {ref: app + "/" + branch, busy: true}
        }
        function requestShaderRetention(profile, branch, keep, apply) {
            requests = requests.concat([[profile, branch, keep, apply]])
            shaderRetention = {profile, branch, keep, canApply: !apply, message: "Retention result"}
        }
    }
    Uke.ShaderShortcutPanel {
        id: panel
        settings: model
        readOnly: false
        width: 620
    }

    function test_flatpakBranchSelection() {
        const source = findChild(panel, "shaderSource")
        const apps = findChild(panel, "shaderFlatpakApp")
        const create = findChild(panel, "createShaderShortcut")
        const preview = findChild(panel, "shaderRetentionPreview")
        const refresh = findChild(panel, "refreshShaderFlatpaks")
        source.currentIndex = 1
        source.activated(1)
        verify(model.shaderFlatpaks.busy)
        verify(apps.visible && !preview.enabled && !create.enabled && !refresh.enabled)
        const stable = {app: "org.kde.haruna", branch: "stable", ref: "org.kde.haruna/stable", title: "Haruna (stable)"}
        const beta = {app: "org.kde.haruna", branch: "beta", ref: "org.kde.haruna/beta", title: "Haruna (beta)"}
        model.shaderFlatpaks = {applications: [stable, beta]}
        tryCompare(apps, "count", 3)
        verify(!create.enabled && !preview.enabled)
        apps.activated(2)
        tryCompare(apps, "currentIndex", 2)
        verify(create.enabled && preview.enabled)
        create.clicked()
        compare(model.flatpakRequests[0], ["org.kde.haruna", "beta", 128, true])
        refresh.clicked()
        verify(!create.enabled && !preview.enabled)
        model.shaderFlatpaks = {applications: [stable]}
        tryCompare(apps, "currentIndex", 0)
        verify(!create.enabled && !preview.enabled)
        source.currentIndex = 0
        source.activated(0)
        verify(!apps.visible && preview.visible)
    }

    function test_flatpakFreshCacheUsesSelectedBranch() {
        const source = findChild(panel, "shaderSource")
        const apps = findChild(panel, "shaderFlatpakApp")
        const launch = findChild(panel, "launchFlatpakWithFreshCache")
        const result = findChild(panel, "flatpakColdLaunchResult")
        const stable = {app: "org.kde.haruna", branch: "stable", ref: "org.kde.haruna/stable", title: "Haruna (stable)"}
        const beta = {app: "org.kde.haruna", branch: "beta", ref: "org.kde.haruna/beta", title: "Haruna (beta)"}

        verify(!launch.visible)
        source.currentIndex = 1
        apps.activated(0)
        model.shaderFlatpaks = {applications: [stable, beta]}
        verify(launch.visible && !launch.enabled)
        apps.activated(2)
        verify(launch.enabled)
        panel.readOnly = true
        verify(!launch.enabled)
        panel.readOnly = false
        findChild(panel, "shaderBudget").value = 192
        launch.clicked()
        compare(model.coldLaunchRequests, [[beta.app, beta.branch, 192]])
        verify(!launch.enabled && result.visible)
        model.flatpakColdLaunch = {ref: beta.ref, message: "Requested beta launch"}
        compare(result.text, "Requested beta launch")
        apps.activated(1)
        verify(!result.visible && launch.enabled)
        source.currentIndex = 0
        findChild(panel, "shaderBudget").value = 128
    }

    function test_flatpakRetentionStaysWithBranch() {
        const source = findChild(panel, "shaderSource")
        const apps = findChild(panel, "shaderFlatpakApp")
        const preview = findChild(panel, "shaderRetentionPreview")
        const review = findChild(panel, "shaderRetentionReview")
        const dialog = panel.confirmation
        const accept = findChild(dialog, "shaderRetentionConfirm")
        const stable = {app: "org.kde.haruna", branch: "stable", ref: "org.kde.haruna/stable", title: "Haruna (stable)"}
        const beta = {app: "org.kde.haruna", branch: "beta", ref: "org.kde.haruna/beta", title: "Haruna (beta)"}
        model.requests = []
        source.currentIndex = 1
        model.shaderFlatpaks = {applications: [stable, beta]}
        apps.activated(2)
        preview.clicked()
        compare(model.requests[0], [beta.app, beta.branch, 2, false])
        verify(review.visible)
        review.clicked()
        tryCompare(dialog, "visible", true)
        verify(accept.enabled)
        apps.activated(1)
        verify(!review.visible && !accept.enabled)
        dialog.reject()
        compare(model.requests.length, 1)

        preview.clicked()
        compare(model.requests[1], [stable.app, stable.branch, 2, false])
        review.clicked()
        tryCompare(dialog, "visible", true)
        accept.clicked()
        compare(model.requests[2], [stable.app, stable.branch, 2, true])
        verify(!review.visible)
        source.currentIndex = 0
        model.requests = []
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
        compare(model.requests[0], ["vulkan-test", "", 1, false])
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
        compare(model.requests[1], ["vulkan-test", "", 1, true])
        verify(!review.visible)
    }
}
