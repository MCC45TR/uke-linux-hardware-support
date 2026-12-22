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
    property bool browsingCatalog: false
    property bool closingAfterLight: false
    property var navigationActions: []
    pageStack.columnView.columnResizeMode: Kirigami.ColumnView.SingleColumn
    pageStack.onCurrentItemChanged: {
        if (!initialized || changingPage) return
        if (!pageStack.currentItem || pageStack.currentItem.objectName !== "guidePage") backend.leaveGuide()
        backend.settings.stop()
        if (pageStack.currentItem && pageStack.currentItem.objectName === "waydroidPage") backend.waydroid.open()
        else backend.waydroid.close()
        if (pageStack.currentItem && pageStack.currentItem.objectName === "topicPage") backend.settings.open(pageStack.currentItem.topicId)
        if (pageStack.currentItem && pageStack.currentItem.objectName === "areaPage") {
            browsingCatalog = false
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
        changingPage = true
        try {
            browsingCatalog = false
            backend.settings.close()
            backend.waydroid.close()
            backend.selectArea(index)
            pageStack.clear()
            pushPage(areaPage, {areaIndex: 0})
            if (index === 1) {
                if (backend.settings.open("charging")) pushPage(topicPage, {topicId: "charging"})
            } else if (index > 0) {
                pushPage(areaPage, {areaIndex: index})
            }
            if (globalDrawer.modal) globalDrawer.close()
        } finally { changingPage = false }
    }
    function openCatalog(area = -1) {
        changingPage = true
        try {
            backend.leaveGuide()
            backend.waydroid.close()
            backend.settings.stop()
            if (pageStack.currentItem && pageStack.currentItem.objectName === "guidePage") pageStack.pop()
            browsingCatalog = true
            if (pageStack.currentItem && pageStack.currentItem.objectName === "catalogPage") pageStack.currentItem.focusSearch()
            else pushPage(catalogPage, {initialArea: area})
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
    function openTopic(id) {
        changingPage = true
        try {
            backend.leaveGuide()
            backend.waydroid.close()
            const firstFace = firstFaceSetup && id === "face-unlock"
            firstFaceSetup = false
            if (backend.settings.open(id))
                pushPage(topicPage, {topicId: backend.settings.topic.id, firstFace: firstFace})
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
            backend.leaveGuide()
            backend.settings.stop()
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
            backend.settings.stop()
            if (!pageStack.currentItem || pageStack.currentItem.objectName !== "waydroidPage") pushPage(waydroidPage)
        } finally { changingPage = false }
    }
    Component {
        id: navigationAction
        Kirigami.Action {
            required property int areaIndex
            objectName: "navigate_" + backend.areas[areaIndex].id
            text: backend.areas[areaIndex].title
            icon.name: themeIcons.names[backend.areas[areaIndex].icon]
            checkable: true
            checked: !root.browsingCatalog && backend.section === areaIndex
            onTriggered: root.showArea(areaIndex)
        }
    }
    Kirigami.Action {
        id: keyboardAction
        text: i18n("Keyboard")
        icon.name: "input-keyboard-virtual"
        checked: pageStack.currentItem && pageStack.currentItem.objectName === "keyboardPage"
        onTriggered: {
            if (!checked) {
                backend.leaveGuide()
                backend.settings.stop()
                pushPage(keyboardPage)
            }
            if (globalDrawer.modal)
                globalDrawer.close()
        }
    }
    Kirigami.Action { id: catalogSeparator; separator: true }
    Kirigami.Action {
        id: catalogAction
        text: i18n("Search settings")
        icon.name: themeIcons.names["edit-find"]
        checkable: true
        checked: root.browsingCatalog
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
    Shortcut { sequence: "Alt+Left"; enabled: pageStack.depth > 1; onActivated: pageStack.pop() }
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
        let items = []
        for (let area of backend.areas) items.push(navigationAction.createObject(root, {areaIndex: area.index}))
        items.push(keyboardAction, catalogSeparator, catalogAction)
        navigationActions = items
        pushPage(areaPage, {areaIndex: 0})
        if (backend.guide.id !== undefined) pushPage(guidePage)
        initialized = true
    }
}
