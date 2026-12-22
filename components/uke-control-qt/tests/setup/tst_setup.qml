// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import org.kde.plasmasetup

Item {
    id: root
    width: 420
    height: 440
    function i18nd(domain, message) { return message }
    Loader {
        id: loader
        anchors.fill: parent
        source: "../../data/first-setup/face/main.qml"
    }
    SignalSpy { id: next; target: loader.item; signalName: "nextRequested" }
    TestCase {
        name: "FirstFaceSetup"
        when: windowShown
        function test_choice() {
            compare(loader.status, Loader.Ready)
            const page = loader.item
            const request = findChild(page, "request")
            const setup = findChild(page.contentItem, "setupFace")
            const skip = findChild(page.contentItem, "skipFace")
            compare(request.account, "")
            verify(page.available && page.nextEnabled)
            page.onPageActivated()
            tryVerify(() => skip.activeFocus)
            keyClick(Qt.Key_Space)
            compare(next.count, 1)
            compare(request.account, "")
            setup.click()
            compare(request.account, "alice")
            compare(next.count, 2)
            skip.click()
            compare(request.account, "")
            compare(next.count, 3)
            setup.click()
            AccountController.username = "bob"
            compare(request.account, "")
            setup.click()
            compare(request.account, "bob")
            AccountController.password = "changed"
            compare(request.account, "")
            request.allow = false
            setup.click()
            verify(page.failed)
            compare(next.count, 5)
            request.allow = true
            skip.click()
            verify(page.nextEnabled)
            compare(next.count, 6)
            root.width = 230
            root.height = 150
            tryVerify(() => page.contentItem.contentHeight > root.height)
            tryVerify(() => skip.width <= page.contentItem.availableWidth)
            AccountController.hasExistingUsers = true
            verify(!page.available)
        }
    }
}
