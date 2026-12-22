import QtQuick
import QtTest
import "../../qml" as Keyboard

Item {
    id: fixture
    width: 430
    height: 180

    TextInput {
        id: editor
        focus: true
        width: parent.width
        height: 40
    }

    Keyboard.SuggestionBar {
        id: bar
        anchors.bottom: parent.bottom
        width: parent.width
    }

    SignalSpy {
        id: candidateSpy
        target: bar
        signalName: "candidateChosen"
    }

    SignalSpy {
        id: emojiSpy
        target: bar
        signalName: "emojiRequested"
    }

    SignalSpy {
        id: emojiChosenSpy
        target: bar
        signalName: "emojiChosen"
    }

    TestCase {
        name: "SuggestionBar"
        when: windowShown

        function init() {
            fixture.width = 430
            bar.emojiOpen = false
            bar.suggestions = ["gün", "güneş"]
            editor.forceActiveFocus()
            candidateSpy.clear()
            emojiSpy.clear()
            emojiChosenSpy.clear()
        }

        function test_picks_the_visible_candidate_without_taking_focus() {
            const candidate = findChild(bar, "candidate-1")
            verify(candidate !== null)
            compare(candidate.text, "güneş")
            mouseClick(candidate)
            compare(candidateSpy.count, 1)
            compare(candidateSpy.signalArguments[0][0], 1)
            verify(editor.activeFocus)
        }

        function test_emoji_remains_available_without_suggestions() {
            bar.suggestions = []
            const emoji = findChild(bar, "emoji")
            verify(emoji !== null)
            mouseClick(emoji)
            compare(emojiSpy.count, 1)
            verify(bar.emojiOpen)
            tryVerify(() => findChild(bar, "emoji-view").progressShown === 1)
            tryVerify(() => !!findChild(bar, "emoji-0"))
            const first = findChild(bar, "emoji-0")
            verify(first !== null)
            const second = findChild(bar, "emoji-1")
            tryVerify(() => second !== null && second.x > first.x)
            mouseClick(first)
            compare(emojiChosenSpy.count, 1)
            compare(emojiChosenSpy.signalArguments[0][0].codePointAt(0), 0x1F600)
            verify(!bar.emojiOpen)
            compare(candidateSpy.count, 0)
            verify(editor.activeFocus)
        }

        function test_deferred_categories_and_cleanup() {
            const view = findChild(bar, "emoji-view")
            compare(view.item, null)
            bar.emojiOpen = true
            verify(findChild(view, "emoji-placeholder").visible)
            bar.emojiOpen = false
            wait(100)
            compare(view.item, null)
            bar.emojiOpen = true
            tryVerify(() => view.ready && view.canBrowse)
            // The animated real may compare approximately equal one frame early.
            tryVerify(() => view.progressShown === 1)
            verify(!findChild(view, "emoji-placeholder").visible)
            const initialGrid = findChild(view, "emoji-grid")
            view.progressShown = 0.25
            const placeholder = findChild(view, "emoji-placeholder")
            verify(placeholder.visible)
            const firstCell = placeholder.children[0]
            compare(firstCell.x + firstCell.width / 2, initialGrid.x + initialGrid.cellWidth / 2)
            compare(firstCell.y + firstCell.height / 2, initialGrid.y + initialGrid.cellHeight / 2)
            view.progressShown = 1
            compare(view.count, 24)
            verify(view.item.categoryCount >= 10)
            fixture.width = 168
            mouseClick(findChild(bar, "emoji-categories"))
            tryVerify(() => view.item.choosingGroup)
            mouseClick(findChild(bar, "emoji-group-1"))
            tryVerify(() => view.count >= 100)
            const grid = findChild(view, "emoji-grid")
            tryVerify(() => !!grid.itemAtIndex(0))
            compare(grid.itemAtIndex(0).text, "😀")
            verify(grid.itemAtIndex(0).Accessible.name.length > 0)
            verify(!grid.itemAtIndex(view.count - 1))
            const end = view.item.glyph(view.count - 1)
            bar.moveSelection(-1)
            bar.moveSelection(-1)
            bar.moveSelection(-1)
            tryVerify(() => !!grid.itemAtIndex(view.count - 1))
            bar.chooseSelection()
            compare(emojiChosenSpy.signalArguments[0][0], end)
            verify(editor.activeFocus)
            tryCompare(view, "item", null)
        }

        function test_keyboard_selects_category_and_preserves_sequence() {
            const view = findChild(bar, "emoji-view")
            bar.emojiOpen = true
            tryVerify(() => view.ready && view.canBrowse)
            compare(view.item.glyph(12), "❤️")
            bar.moveSelection(-1)
            bar.moveSelection(-1)
            bar.chooseSelection()
            tryVerify(() => view.item.choosingGroup)
            bar.moveSelection(1)
            bar.moveSelection(1)
            bar.chooseSelection()
            tryVerify(() => view.item.group === 1 && view.count > 100)
            compare(emojiChosenSpy.count, 0)
            bar.moveSelection(1)
            bar.chooseSelection()
            compare(emojiChosenSpy.signalArguments[0][0], "😀")
            compare(candidateSpy.count, 0)
            verify(editor.activeFocus)
        }

        function test_emoji_stays_within_a_narrow_bar() {
            fixture.width = 160
            bar.suggestions = ["çok uzun bir kelime önerisi", "ikinci uzun bir öneri"]
            const emoji = findChild(bar, "emoji")
            verify(emoji !== null)
            const view = findChild(bar, "emoji-view")
            for (const open of [false, true, false]) {
                bar.emojiOpen = open
                if (open)
                    tryVerify(() => view.ready)
                verify(waitForRendering(bar))
                const left = emoji.mapToItem(bar, 0, 0).x
                verify(left >= 0)
                verify(left + emoji.width <= bar.width)
                if (open) {
                    const first = findChild(view, "emoji-0")
                    verify(first.width >= 36)
                    verify(first.mapToItem(bar, first.width, 0).x <= left)
                }
            }
        }
    }
}
