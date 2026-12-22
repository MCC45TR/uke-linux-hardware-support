// SPDX-License-Identifier: MIT
import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
import "../src/qml" as Uke

Item {
    Kirigami.ApplicationWindow {
        id: window
        width: 440
        height: 640
        visible: true
        pageStack.initialPage: cards

        Component {
            id: cards
            FormCard.FormCardPage {
                title: "Cards"
                background: Uke.PageSurface {}
                Item {}
            }
        }
        Component {
            id: keyboard
            Kirigami.ScrollablePage {
                title: "Keyboard"
                background: Uke.PageSurface { form: false }
                Item {}
            }
        }
        FormCard.FormCardPage { id: referenceCards; width: 100; height: 100; x: -120; Item {} }
        Kirigami.ScrollablePage { id: referenceKeyboard; width: 100; height: 100; x: -120; Item {} }
    }

    TestCase {
        name: "PageSurface"
        when: window.visible && window.pageStack.currentItem !== null

        function test_singleColumn() {
            failOnWarning(/.*PageRow.qml.*non-bindable.*/)
            failOnWarning(/.*::gradient.*/)
            const stack = window.pageStack
            const first = stack.currentItem
            wait(500)
            tryCompare(first.background, "color", referenceCards.background.color)
            for (const component of [cards, keyboard]) {
                const page = stack.push(component)
                tryCompare(stack, "currentItem", page)
                const reference = component === cards ? referenceCards : referenceKeyboard
                tryCompare(page.background, "color", reference.background.color)
                wait(500)
                stack.pop()
                tryCompare(stack, "currentItem", first)
                wait(500)
            }
        }
    }
}
