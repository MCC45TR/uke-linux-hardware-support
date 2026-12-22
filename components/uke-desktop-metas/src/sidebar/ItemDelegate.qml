// SPDX-License-Identifier: MIT
import QtQuick
import org.kde.desktop as Desktop

Desktop.ItemDelegate {
    id: row

    Component.onCompleted: {
        if (row.index !== 0 || Qt.application.name !== "systemsettings")
            return
        const view = row.ListView.view
        if (!view || view.reuseItems || view.section.property !== "categoryDisplayRole")
            return
        for (let parentItem = view.parent; parentItem; parentItem = parentItem.parent) {
            if (!String(parentItem).startsWith("CategoriesPage_") || parentItem.searchMode !== false)
                continue
            const page = parentItem
            const originalBuffer = view.cacheBuffer
            const oneRow = Math.ceil(row.height)
            if (oneRow <= 0 || originalBuffer <= oneRow)
                return
            // Keep search results on the original model's allocation policy.
            view.cacheBuffer = Qt.binding(function() { return page.searchMode ? originalBuffer : oneRow })
            view.reuseItems = Qt.binding(function() { return !page.searchMode })
            return
        }
    }
}
