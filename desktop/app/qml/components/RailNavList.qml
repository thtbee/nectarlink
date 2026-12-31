// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The app's page buttons in the navigation rail (#1062): Home stays first and
// Settings stays last; everything in between can be reordered by dragging
// (or pressing and holding), Alt+Up/Down (or Ctrl+Shift+Up/Down), the context
// menu, or the Reorder pages sheet. Works standalone or inside NavRail's
// scrolling Flickable (with edge auto-scroll during drag).
Item {
    id: list

    property string currentPage: "home"
    property int notificationsBadge: 0
    property int messagesBadge: 0
    property int callsBadge: 0
    property bool compact: false
    property int spacing: 8
    // Page keys hidden by capability, or by the user (#1608): kept out of the
    // rail without scrambling the saved order of the rest. Hiding the page on
    // show goes Home; a hidden page opened later (from the Command Palette or
    // a link) stays open.
    property var hiddenPages: []
    onHiddenPagesChanged: {
        if (Array.isArray(hiddenPages) && hiddenPages.indexOf(currentPage) >= 0)
            pageSelected("home")
    }
    // Forwarded to each NavItem's press-and-hold timer.
    property int holdDelayMs: 280
    // Optional enclosing Flickable (NavRail's navFlick): enables auto-scroll
    // near the top/bottom edges during drag and bounds drop checks to the
    // visible scroll viewport.
    property Flickable scrollFlick: null

    signal pageSelected(string pageKey)
    signal reorderSheetRequested
    signal itemFocused(Item item)

    readonly property var defaultMovable: ["notifications", "messages", "calls", "photos", "apps", "deck", "guide", "adb"]
    readonly property var fullMovable: {
        let saved = []
        try { saved = JSON.parse(Preferences.railPages || "[]") } catch (e) { saved = [] }
        const kept = []
        if (Array.isArray(saved)) {
            for (const raw of saved) {
                const key = String(raw || "").trim().toLowerCase()
                if (defaultMovable.indexOf(key) >= 0 && kept.indexOf(key) < 0)
                    kept.push(key)
            }
        }
        for (const def of defaultMovable) {
            if (kept.indexOf(def) < 0)
                kept.push(def)
        }
        return kept
    }
    readonly property var visibleMovable: {
        const hidden = Array.isArray(hiddenPages) ? hiddenPages : []
        // The adb page is there only while adb commands are on (#1733).
        return fullMovable.filter(k => hidden.indexOf(k) < 0 && (k !== "adb" || AdbCommands.enabled))
    }
    // The rail keeps Settings below the list (a very short window, where the
    // list scrolls): it's not one of the items here then.
    property bool settingsPinned: false
    readonly property int totalCount: visibleMovable.length + 2
    readonly property var shownPages: ["home"].concat(visibleMovable).concat(settingsPinned ? [] : ["settings"])
    // The last slot a page can be moved to: the one before Settings.
    readonly property int lastMovable: itemCount - (settingsPinned ? 1 : 2)
    // Read again only when the displayed order or visibility changes, so badge
    // or page changes never rebuild the items or interrupt a drag.
    readonly property string shownKey: shownPages.join("\n")
    // The items stay as the pages change places; one that's new comes in.
    SyncModel { id: listed }
    property bool filled: false
    function syncPages() { listed.sync(shownKey.split("\n").map(key => ({ id: key }))) }
    onShownKeyChanged: {
        dragFrom = -1
        syncPages()
    }
    Component.onCompleted: {
        syncPages()
        filled = true
    }
    readonly property int itemCount: shownPages.length
    readonly property int fullItemHeight: Theme.fluent ? 52 : 54
    readonly property int compactItemHeight: Theme.fluent ? 46 : 48
    // Icons without their names, for a short window.
    readonly property int iconItemHeight: 40
    property bool iconOnly: false
    readonly property int itemHeight: iconOnly ? iconItemHeight : compact ? compactItemHeight : fullItemHeight
    readonly property int pitch: itemHeight + spacing

    implicitWidth: Theme.railWidth
    implicitHeight: itemCount > 0 ? itemCount * itemHeight + (itemCount - 1) * spacing : 0

    property string hoveredNav: ""
    property int builtCount: 0

    // The item being dragged (its slot in shownPages) and how far down it is.
    property int dragFrom: -1
    property real dragY: 0
    property real dragGrab: 0
    property point dragScenePos: Qt.point(0, 0)
    property real autoScrollVelocity: 0
    readonly property int dragTo: dragFrom < 0 ? -1 : dropIndex(dragY)

    onDragFromChanged: {
        if (dragFrom < 0)
            autoScrollVelocity = 0
    }

    function iconFor(key) {
        switch (key) {
        case "home": return Icons.home
        case "notifications": return Icons.bell
        case "messages": return Icons.messages
        case "calls": return Icons.call
        case "photos": return Icons.photo
        case "apps": return Icons.apps
        case "deck": return Icons.deck
        case "guide": return Icons.book
        case "adb": return Icons.terminal
        case "settings": return Icons.settings
        default: return Icons.home
        }
    }

    function labelFor(key) {
        switch (key) {
        case "home": return qsTr("Home")
        case "notifications": return qsTr("Notifications", "Side rail label; keep it short")
        case "messages": return qsTr("Messages")
        case "calls": return qsTr("Calls")
        case "photos": return qsTr("Photos")
        case "apps": return qsTr("Apps")
        case "deck": return qsTr("Deck")
        case "guide": return qsTr("Guide")
        case "adb": return "adb"
        case "settings": return qsTr("Settings")
        default: return ""
        }
    }

    function badgeFor(key) {
        switch (key) {
        case "notifications": return notificationsBadge
        case "messages": return messagesBadge
        case "calls": return callsBadge
        default: return 0
        }
    }

    function isSelected(key) {
        if (key === "home")
            return currentPage === "home" || currentPage === "timeline" || currentPage === "chat"
        return currentPage === key
    }

    function isMovable(key) {
        return key !== "home" && key !== "settings" && visibleMovable.length > 1
    }

    function itemForPage(pageKey) {
        for (let i = 0; i < navRepeater.count; ++i) {
            const it = navRepeater.itemAt(i)
            if (it && it.pageKey === pageKey)
                return it
        }
        return null
    }

    function selectedItem() {
        for (let i = 0; i < navRepeater.count; ++i) {
            const it = navRepeater.itemAt(i)
            if (it && it.selected)
                return it
        }
        return null
    }

    // Where the item at `index` sits while the one at `from` is dragged over
    // slot `to`: Home (0) and Settings (last) stay pinned, and the movable
    // items between them make room.
    function slotDuringDrag(index, from, to) {
        if (from < 0 || index === from || index === 0 || index > lastMovable)
            return index
        if (from < to && index > from && index <= to)
            return index - 1
        if (from > to && index >= to && index < from)
            return index + 1
        return index
    }

    // The slot a dragged item lands on, clamped between Home and Settings.
    function dropIndex(y) {
        if (visibleMovable.length <= 0)
            return -1
        return Math.max(1, Math.min(lastMovable, Math.round(y / pitch)))
    }

    function updateDragPosition() {
        if (dragFrom < 0)
            return
        const at = list.mapFromItem(null, dragScenePos.x, dragScenePos.y)
        const minY = list.pitch
        const maxY = list.lastMovable * list.pitch
        list.dragY = Math.max(minY, Math.min(maxY, at.y - list.dragGrab))
    }

    function isInsideDropZone(scenePos) {
        if (list.scrollFlick) {
            const fat = list.scrollFlick.mapFromItem(null, scenePos.x, scenePos.y)
            return fat.x >= -24 && fat.x <= list.scrollFlick.width + 24
                && fat.y >= -list.pitch / 2 && fat.y <= list.scrollFlick.height + list.pitch / 2
        }
        const at = list.mapFromItem(null, scenePos.x, scenePos.y)
        return at.x >= -24 && at.x <= list.width + 24
            && at.y >= -list.pitch / 2 && at.y <= list.height + list.pitch / 2
    }

    function updateAutoScroll() {
        const f = list.scrollFlick
        if (!f || list.dragFrom < 0) {
            list.autoScrollVelocity = 0
            return
        }
        const maxY = Math.max(0, f.contentHeight - f.height)
        if (maxY <= 0.5) {
            list.autoScrollVelocity = 0
            return
        }
        const fat = f.mapFromItem(null, list.dragScenePos.x, list.dragScenePos.y)
        if (fat.x < -24 || fat.x > f.width + 24
                || fat.y < -list.pitch / 2 || fat.y > f.height + list.pitch / 2) {
            list.autoScrollVelocity = 0
            return
        }
        const edgeZone = Math.min(Math.max(28, list.itemHeight * 0.75), f.height * 0.3)
        if (fat.y < edgeZone && f.contentY > 0.01) {
            const t = Math.max(0, Math.min(1, (edgeZone - fat.y) / edgeZone))
            list.autoScrollVelocity = -(140 + 240 * t)
        } else if (fat.y > f.height - edgeZone && f.contentY < maxY - 0.01) {
            const t = Math.max(0, Math.min(1, (fat.y - (f.height - edgeZone)) / edgeZone))
            list.autoScrollVelocity = 140 + 240 * t
        } else {
            list.autoScrollVelocity = 0
        }
    }

    // Translates a move among visible movable pages into a target index in the
    // full canonical list, keeping any capability-hidden pages in place.
    function fullIndexForVisibleMove(pageKey, visibleFrom, visibleTo) {
        const vis = visibleMovable
        if (visibleFrom < 0 || visibleTo < 0 || visibleFrom >= vis.length || visibleTo >= vis.length || visibleFrom === visibleTo)
            return -1
        const anchorKey = vis[visibleTo]
        const rest = fullMovable.filter(k => k !== pageKey)
        const anchorPos = rest.indexOf(anchorKey)
        if (anchorPos < 0)
            return -1
        return visibleTo > visibleFrom ? anchorPos + 1 : anchorPos
    }

    function movePageToVisible(pageKey, visibleTo) {
        const visibleFrom = visibleMovable.indexOf(pageKey)
        const fullTo = fullIndexForVisibleMove(pageKey, visibleFrom, visibleTo)
        if (fullTo >= 0)
            Preferences.moveRailPage(pageKey, fullTo)
    }

    // A move asked for by an item itself: run after its key/mouse handler
    // returns. Focus follows it.
    function moveSoon(pageKey, visibleTo, keepFocus) {
        Qt.callLater(() => {
            list.movePageToVisible(pageKey, visibleTo)
            if (keepFocus)
                Qt.callLater(() => list.focusPage(pageKey))
        })
    }

    function focusPage(pageKey) {
        const it = itemForPage(pageKey)
        if (!it)
            return
        it.forceActiveFocus(Qt.TabFocusReason)
        // It had it all along, and is somewhere else now.
        list.itemFocused(it)
    }

    property string menuPageKey: ""
    property bool menuByKeyboard: false
    property bool openingSheetFromMenu: false

    function menuEntries(pageKey) {
        const at = visibleMovable.indexOf(pageKey)
        const entries = []
        if (at >= 0) {
            if (at > 0)
                entries.push({ key: "up", label: qsTr("Move up"), icon: Icons.chevronUp })
            if (at < visibleMovable.length - 1)
                entries.push({ key: "down", label: qsTr("Move down"), icon: Icons.chevronDown })
            if (entries.length > 0)
                entries.push({ separator: true })
        }
        entries.push({ key: "reorder", label: qsTr("Reorder pages…"), icon: Icons.listBullets })
        if (Preferences.railPagesCustom)
            entries.push({ key: "reset", label: qsTr("Reset order"), icon: Icons.refresh })
        return entries
    }

    function openMenu(source, x, y, pageKey, byKeyboard) {
        const entries = menuEntries(pageKey)
        if (entries.length === 0)
            return
        menuPageKey = pageKey
        menuByKeyboard = byKeyboard
        openingSheetFromMenu = false
        menu.openAt(source, x, y, entries, byKeyboard)
    }

    function act(actionKey, pageKey) {
        const at = visibleMovable.indexOf(pageKey)
        if (actionKey === "up" && at > 0) {
            moveSoon(pageKey, at - 1, menuByKeyboard)
        } else if (actionKey === "down" && at >= 0 && at < visibleMovable.length - 1) {
            moveSoon(pageKey, at + 1, menuByKeyboard)
        } else if (actionKey === "reorder") {
            openingSheetFromMenu = true
            list.reorderSheetRequested()
        } else if (actionKey === "reset") {
            const restoreFocus = menuByKeyboard
            Qt.callLater(() => {
                Preferences.resetRailPages()
                if (restoreFocus)
                    Qt.callLater(() => list.focusPage(pageKey))
            })
        }
    }

    Timer {
        id: autoScrollTimer
        interval: 16
        repeat: true
        property double lastTick: 0
        running: list.dragFrom >= 0 && list.autoScrollVelocity !== 0
        onRunningChanged: {
            if (running)
                lastTick = Date.now()
        }
        onTriggered: {
            const f = list.scrollFlick
            if (!f || list.dragFrom < 0 || list.autoScrollVelocity === 0) {
                list.autoScrollVelocity = 0
                return
            }
            const now = Date.now()
            const dt = Math.min(0.05, Math.max(0.008, (now - lastTick) / 1000))
            lastTick = now
            const maxY = Math.max(0, f.contentHeight - f.height)
            const nextY = Math.max(0, Math.min(maxY, f.contentY + list.autoScrollVelocity * dt))
            if (Math.abs(nextY - f.contentY) > 0.01) {
                f.contentY = nextY
                list.updateDragPosition()
            }
            if ((list.autoScrollVelocity < 0 && f.contentY <= 0.01)
                    || (list.autoScrollVelocity > 0 && f.contentY >= maxY - 0.01)) {
                list.autoScrollVelocity = 0
            }
        }
    }

    Shortcut {
        sequence: "Esc"
        enabled: list.dragFrom >= 0
        onActivated: list.dragFrom = -1
    }

    // Drop indicator: highlights the target slot and marks the insertion edge
    // with a crisp accent bar as the other buttons glide aside.
    Rectangle {
        id: dropIndicator
        objectName: "navDropIndicator"
        anchors.horizontalCenter: parent.horizontalCenter
        width: 78
        height: list.itemHeight
        y: dropPlace.value
        MotionSpring {
            id: dropPlace
            target: list.dragTo >= 0 ? list.dragTo * list.pitch : 0
            feel: Theme.springSmall
            restDistance: 0.25
            restSpeed: 5
            enabled: !Theme.reduceMotion && dropIndicator.placed
        }
        z: 0
        visible: list.dragFrom >= 0 && list.dragTo >= 0
        // It starts under the item, then goes from place to place.
        property bool placed: false
        function settle() { placed = visible }
        onVisibleChanged: Qt.callLater(dropIndicator.settle)
        radius: Theme.fluent ? 4 : Theme.radiusMd
        color: Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, Theme.dark ? 0.14 : 0.10)
        border.width: 1
        border.color: Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.45)
        Rectangle {
            objectName: "navDropLine"
            visible: list.dragTo >= 0 && list.dragFrom >= 0 && list.dragTo !== list.dragFrom
            anchors.horizontalCenter: parent.horizontalCenter
            y: list.dragTo < list.dragFrom ? -1 : parent.height - 1
            width: 44
            height: 2
            radius: 1
            color: Theme.primary
        }
    }

    // The mark of the page that's shown. It goes with its item while the pages
    // are put in order.
    Marker {
        id: mark
        objectName: "navMarker"
        // By the page, not by the items' own `selected`: those change one
        // after the other, and for a moment none is.
        readonly property Item chosen: {
            for (let i = 0; i < navRepeater.count && list.builtCount >= 0; ++i) {
                const it = navRepeater.itemAt(i)
                if (it && list.isSelected(it.pageKey))
                    return it
            }
            return null
        }
        // One that's lifted has its own, over the frame it's lifted in.
        opacity: chosen && chosen.lifted ? 0 : 1
        z: 1
        at: chosen ? {
            key: chosen.pageKey,
            x: chosen.x + chosen.markAt.x,
            y: chosen.y + chosen.markAt.y,
            width: chosen.markAt.width,
            height: chosen.markAt.height
        } : null
        radius: Theme.fluent ? 1.5 : Theme.pill(chosen ? chosen.markAt.height : 32)
        color: Theme.railMark
        GlassRim {
            visible: Theme.glass && width > 0 && height > 0
            radius: mark.radius
            strength: 1.1
            sheen: 1.05
        }
    }

    Repeater {
        id: navRepeater
        onItemAdded: list.builtCount++
        onItemRemoved: list.builtCount--
        model: listed
        delegate: NavItem {
            id: nav
            required property string rid
            required property int index
            readonly property string modelData: rid
            readonly property string pageKey: modelData
            readonly property bool dragged: list.dragFrom === index

            objectName: "navItem_" + modelData
            anchors.horizontalCenter: parent.horizontalCenter
            y: dragged ? list.dragY : place.y
            z: dragged ? 4 : 1
            RailPlace {
                id: place
                item: nav
                slot: list.slotDuringDrag(nav.index, list.dragFrom, list.dragTo)
                pitch: list.pitch
                held: nav.dragged
                heldAt: list.dragY
                fresh: list.filled
            }

            compact: list.compact
            iconOnly: list.iconOnly
            holdDelayMs: list.holdDelayMs
            iconPath: list.iconFor(modelData)
            text: list.labelFor(modelData)
            badge: list.badgeFor(modelData)
            badgeUrgent: modelData === "calls"
            busy: modelData === "adb" && AdbCommands.busy
            selected: list.isSelected(modelData)
            marked: !dragged
            movable: list.isMovable(modelData)
            contextMenuEnabled: true
            lifted: dragged
            menuActive: menu.opened && list.menuPageKey === modelData
            activeHover: list.dragFrom < 0 && list.hoveredNav === modelData
            onHoveredChanged: {
                if (hovered) list.hoveredNav = modelData
                else if (list.hoveredNav === modelData) list.hoveredNav = ""
            }
            onActiveFocusChanged: if (activeFocus) list.itemFocused(nav)
            onClicked: list.pageSelected(modelData)
            onMenuRequested: (x, y, byKeyboard) => list.openMenu(nav, x, y, modelData, byKeyboard)
            onMoveRequested: (by) => {
                const visibleFrom = index - 1
                const visibleTo = visibleFrom + by
                if (visibleTo < 0 || visibleTo >= list.visibleMovable.length)
                    return
                list.moveSoon(modelData, visibleTo, true)
            }
            onDragStarted: (scenePos) => {
                if (list.scrollFlick)
                    list.scrollFlick.cancelFlick()
                list.dragScenePos = scenePos
                const at = list.mapFromItem(null, scenePos.x, scenePos.y)
                list.hoveredNav = ""
                list.dragGrab = at.y - index * list.pitch
                list.dragY = index * list.pitch
                list.dragFrom = index
                list.updateAutoScroll()
            }
            onDragMoved: (scenePos) => {
                if (list.dragFrom !== index)
                    return
                list.dragScenePos = scenePos
                list.updateDragPosition()
                list.updateAutoScroll()
            }
            onDragFinished: (scenePos) => {
                if (list.dragFrom !== index)
                    return
                list.dragScenePos = scenePos
                const inside = list.isInsideDropZone(scenePos)
                const from = list.dragFrom
                const to = list.dragTo
                list.dragFrom = -1
                if (inside && to >= 1 && to <= list.lastMovable && to !== from)
                    list.moveSoon(modelData, to - 1, false)
            }
            onDragCancelled: {
                if (list && list.dragFrom === index)
                    list.dragFrom = -1
            }
        }
    }

    // Over the whole window, tracked in ModalStack so page-level Escape
    // shortcuts stand down while the rail menu is open.
    ModalLayer {
        id: menuLayer
        parent: list.Window.contentItem ? list.Window.contentItem : list
        anchors.fill: parent
        z: 70
        visible: menu.shown
        modalActive: menu.opened && visible
        initialFocus: menu
        closesWhenCovered: true
        onCoveredByModal: menu.close()

        ContextMenu {
            id: menu
            objectName: "railNavMenu"
            onChosen: (actionKey) => list.act(actionKey, list.menuPageKey)
            onOpenedChanged: {
                if (!opened && list.menuByKeyboard) {
                    const key = list.menuPageKey
                    const keepFocus = !list.openingSheetFromMenu
                    list.menuByKeyboard = false
                    list.openingSheetFromMenu = false
                    if (keepFocus)
                        Qt.callLater(() => list.focusPage(key))
                }
            }
        }
    }
}
