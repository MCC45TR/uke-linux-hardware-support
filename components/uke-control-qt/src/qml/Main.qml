// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.ApplicationWindow {
    id: root
    objectName: "kirigamiWindow"
    title: i18n("Uke Control")
    visible: true
    width: Kirigami.Units.gridUnit * 60
    height: Kirigami.Units.gridUnit * 42
    minimumWidth: Kirigami.Units.gridUnit * 20
    minimumHeight: Kirigami.Units.gridUnit * 24
    property bool firstFaceSetup: false
    property bool initialized: false
    property bool changingPage: false
    readonly property SettingsIndex routes: SettingsIndex { settings: backend.settings }
    property bool closingAfterLight: false
    property var navigationActions: []
    readonly property int selectedArea: {
        const page = pageStack.currentItem
        if (!page) return -1
        switch (page.objectName) {
        case "areaPage": return page.areaIndex
        case "keyboardPage": return 10
        case "waydroidPage": return 11
        case "catalogPage": return 7
        case "topicPage": {
            const key = page.topicId + (page.sectionId ? "/" + page.sectionId : "")
            return routes.destination(key)?.area ?? -1
        }
        default: return -1
        }
    }
    pageStack.columnView.columnResizeMode: Kirigami.ColumnView.SingleColumn
    pageStack.onCurrentItemChanged: {
        if (!initialized || changingPage) return
        if (pageStack.currentItem?.objectName === "guidePage") pageStack.currentItem.resumeDraft()
        else backend.leaveGuide()
        if (pageStack.currentItem?.objectName === "guidePage") backend.settings.stop()
        else if (pageStack.currentItem?.objectName !== "topicPage") backend.settings.close()
        if (pageStack.currentItem && pageStack.currentItem.objectName === "waydroidPage") backend.waydroid.open()
        else backend.waydroid.close()
        if (pageStack.currentItem && pageStack.currentItem.objectName === "topicPage") backend.settings.open(pageStack.currentItem.topicId)
        if (pageStack.currentItem && pageStack.currentItem.objectName === "areaPage") {
            if (pageStack.currentItem.areaIndex < backend.areas.length)
                backend.selectArea(pageStack.currentItem.areaIndex)
        }
    }
    pageStack.onPageRemoved: page => page.destroy()
    function pushPage(component, properties = {}) {
        // Keep the page in the window scene while PageRow inserts it.
        const page = component.createObject(root.pageStack, properties)
        if (page)
            root.pageStack.push(page)
    }
    function showArea(index) {
        const area = index === 8 ? 7 : index // Retired Advanced entry.
        const category = routes.category(area)
        changingPage = true
        try {
            backend.settings.close()
            backend.waydroid.close()
            backend.selectArea(index < backend.areas.length ? index : 0)
            pageStack.clear()
            pushPage(areaPage, {areaIndex: 0})
            if (category.direct === "keyboard") pushPage(keyboardPage)
            else if (category.direct) pushTopic(category.direct, "")
            else if (area > 0) pushPage(areaPage, {areaIndex: area})
            if (globalDrawer.modal) globalDrawer.close()
        } finally { changingPage = false }
    }
    function openCatalog(area = -1) { searchCatalog(area, "") }
    function searchCatalog(area, query) {
        changingPage = true
        try {
            backend.leaveGuide()
            backend.waydroid.close()
            backend.settings.close()
            if (pageStack.currentItem?.objectName === "guidePage") pageStack.pop()
            if (pageStack.currentItem?.objectName === "catalogPage") pageStack.currentItem.focusSearch()
            else pushPage(catalogPage, {initialArea: area, initialQuery: query})
            if (globalDrawer.modal) globalDrawer.close()
        } finally { changingPage = false }
    }
    function openGuide(id) {
        changingPage = true
        try {
            backend.settings.stop()
            backend.waydroid.close()
            if (pageStack.currentItem && pageStack.currentItem.objectName === "guidePage") pageStack.pop()
            if (!backend.openAction(id)) return false
            pushPage(guidePage)
            return true
        } finally { changingPage = false }
    }
    function openDestination(item) {
        if (item.id === "catalog") openCatalog(-1)
        else if (item.id === "waydroid") openWaydroid()
        else if (item.id.startsWith("kcm_")) {
            if (!backend.readOnly && !backend.simulation) backend.settings.openNative(item.id)
        } else if (item.id === "keyboard") {
            backend.leaveGuide()
            backend.settings.close()
            backend.waydroid.close()
            pushPage(keyboardPage, {sectionId: item.section})
        } else openSection(item.id, item.section)
    }
    function pushTopic(id, section) {
        const firstFace = firstFaceSetup && id === "face-unlock"
        firstFaceSetup = false
        if (backend.settings.open(id)) {
            const item = routes.destination(id + "/" + section)
            pushPage(topicPage, {topicId: backend.settings.topic.id, firstFace: firstFace,
                                 sectionId: section, sectionTitle: item?.title ?? ""})
        }
    }
    function openTopic(id) { openSection(id, "") }
    function openSection(id, section) {
        const current = pageStack.currentItem
        if (current?.objectName === "topicPage" && current.topicId === id && current.sectionId === section) return
        changingPage = true
        try {
            backend.leaveGuide()
            backend.waydroid.close()
            pushTopic(id, section)
        } finally { changingPage = false }
    }
    function openSearch() {
        if (pageStack.currentItem && pageStack.currentItem.objectName === "settingsSearchPage") {
            if (globalDrawer.modal) globalDrawer.close()
            pageStack.currentItem.focusSearch()
            return
        }
        changingPage = true
        try {
            if (pageStack.currentItem?.objectName === "guidePage") pageStack.currentItem.saveDraft()
            backend.leaveGuide()
            backend.settings.close()
            backend.waydroid.close()
            pushPage(searchPage)
            if (globalDrawer.modal) globalDrawer.close()
        }
        finally { changingPage = false }
    }
    function openWaydroid() {
        changingPage = true
        try {
            backend.leaveGuide()
            backend.settings.close()
            if (!pageStack.currentItem || pageStack.currentItem.objectName !== "waydroidPage") pushPage(waydroidPage)
        } finally { changingPage = false }
    }
    Component {
        id: navigationAction
        Kirigami.Action {
            required property var category
            objectName: "navigate_" + category.id
            text: category.title
            icon.name: themeIcons.names[category.icon] || category.icon
            checkable: true
            checked: root.selectedArea === category.area
            onTriggered: root.showArea(category.area)
        }
    }
    Component {
        id: navigationSection
        Kirigami.Action { expandible: true }
    }
    Kirigami.Action {
        id: searchAction
        text: i18n("Search settings")
        icon.name: themeIcons.names["edit-find"]
        onTriggered: root.openSearch()
    }
    globalDrawer: Kirigami.GlobalDrawer {
        objectName: "navigationDrawer"
        title: i18n("Uke Control")
        titleIcon: themeIcons.names["preferences-system"]
        handleClosedIcon.name: themeIcons.names["application-menu"]
        handleOpenIcon.name: themeIcons.names["window-close"]
        handleClosedToolTip: i18n("Open navigation")
        handleOpenToolTip: i18n("Close navigation")
        isMenu: false
        modal: !root.wideScreen
        drawerOpen: !modal
        // Kirigami changes drawerOpen internally when a modal drawer closes.
        // Restore the persistent sidebar after returning to a wide window.
        onModalChanged: Qt.callLater(() => { drawerOpen = !modal })
        actions: root.navigationActions
    }
    Component { id: areaPage; AreaPage { appWindow: root } }
    Component { id: catalogPage; CatalogPage { appWindow: root } }
    Component { id: guidePage; GuidePage { appWindow: root } }
    Component { id: topicPage; TopicPage { appWindow: root } }
    Component { id: searchPage; SettingsSearchPage { appWindow: root } }
    Component { id: waydroidPage; WaydroidPage { appWindow: root } }
    Component { id: keyboardPage; KeyboardPage {} }
    ReviewSheet { id: reviewSheet }
    Connections {
        target: backend
        function onReviewChanged() {
            if (backend.review.title !== undefined) reviewSheet.open()
            else reviewSheet.close()
        }
    }
    Connections {
        target: backend.settings
        function onChanged() {
            if (root.closingAfterLight && !(backend.settings.notificationLed || {}).settling) {
                root.closingAfterLight = false
                root.close()
            }
        }
    }
    Shortcut { sequences: [StandardKey.Quit]; onActivated: root.close() }
    Shortcut { sequence: "Ctrl+K"; onActivated: root.openSearch() }
    // Kirigami owns StandardKey.Back and Forward, including Alt+Left.
    function goBack() { pageStack.goBack() }
    onClosing: event => {
        if ((backend.settings.packageOperation || {}).running || backend.settings.chargingThresholds.applying) {
            event.accepted = false
            return
        }
        const led = backend.settings.notificationLed || {}
        if (led.testing || led.settling) {
            event.accepted = false
            closingAfterLight = true
            backend.settings.stopLedPreview()
            return
        }
        backend.cancelRead()
        backend.settings.close()
        backend.waydroid.close()
    }
    Component.onCompleted: {
        const items = [searchAction, navigationAction.createObject(root, {category: routes.category(0)})]
        for (const group of routes.groups) {
            const heading = navigationSection.createObject(root, {text: group.title})
            heading.icon.name = group.icon
            for (const area of group.areas)
                heading.children.push(navigationAction.createObject(heading, {category: routes.category(area)}))
            items.push(heading)
        }
        navigationActions = items
        pushPage(areaPage, {areaIndex: 0})
        if (backend.guide.id !== undefined) pushPage(guidePage)
        initialized = true
    }
}
