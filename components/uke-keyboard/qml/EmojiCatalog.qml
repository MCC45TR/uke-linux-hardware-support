// Imported by URL only when the picker opens. Keep the Plasma data model
// and its plugin out of the login, lock and typing startup paths.
import QtQuick
import org.kde.plasma.emoji as Emoji

QtObject {
    id: catalog
    readonly property Emoji.EmojiModel all: Emoji.EmojiModel {}
    // Category names are localized. Identify Smileys by its symbol.
    readonly property var categories: {
        const names = Array.from(all.categories)
        const first = names.findIndex(name => all.findFirstEmojiForCategory(name) === "😀")
        if (first > 0)
            names.unshift(names.splice(first, 1)[0])
        return names
    }
    property int group: 0
    readonly property Emoji.CategoryModelFilter entries: Emoji.CategoryModelFilter {
        sourceModel: catalog.all
        category: catalog.categories[catalog.group] ?? ""
    }
    function icon(index) {
        return all.findFirstEmojiForCategory(categories[index])
    }
    function glyph(index) {
        return entries.data(entries.index(index, 0), Qt.DisplayRole)
    }
}
