// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The devices pinned to the navigation rail (#873), in the user's order, with
// More under them for the rest. It fills the room it's given from the bottom:
// items with names while they fit, a long name on two lines (#1066) and then
// on one, then compact ones without (the names are in their tooltips), and
// only then do the last pins fold into More.
Item {
    id: stack
    // Pinned devices that are paired, by ID, in the user's order.
    property var pinnedIds: []
    // The device the pages show (a row of DeviceList).
    property int currentIndex: 0
    // What's waiting on each device, by device ID.
    property var badges: ({})
    // The device list opened from More is showing.
    property bool menuOpen: false

    signal picked(int row)
    signal moreRequested
    // Keyboard focus was on an item that's gone and nothing here can take it.
    signal focusReleased

    readonly property int gap: 2
    readonly property int fullHeight: 52
    readonly property int compactHeight: 38
    // Full items with room for a second line of name, all of them alike so
    // the rail keeps its rhythm.
    readonly property int tallHeight: fullHeight + Math.round(nameProbe.lineHeight)

    readonly property bool hasOthers: DeviceList.count > pinnedIds.length
    readonly property int wanted: pinnedIds.length + (hasOthers ? 1 : 0)
    // Whether a name the rail may show needs a second line: a pin's, or the
    // shown device's when it isn't pinned (More stands for it then). Read
    // from all of them, not just the ones that fit, so what fits doesn't
    // depend on itself.
    readonly property bool namesWrap: {
        if (DeviceList.revision < 0 || nameMetrics.height <= 0)
            return false
        const room = moreItem.labelWidth
        const upper = nameProbe.font.capitalization === Font.AllUppercase
        const ids = currentId.length > 0 && pinnedIds.indexOf(currentId) < 0
            ? pinnedIds.concat([currentId]) : pinnedIds
        for (const id of ids) {
            const row = DeviceList.rowOf(id)
            const name = row >= 0 ? DeviceList.deviceNameAt(row) : ""
            if (name.length > 0 && nameMetrics.advanceWidth(upper ? name.toUpperCase() : name) > room)
                return true
        }
        return false
    }
    // The height all of it takes with names (on two lines where one needs
    // them, and on one), and without: the rail gives it room from its gaps.
    readonly property int tallNeed: namesWrap ? need(wanted, tallHeight) : fullNeed
    readonly property int fullNeed: need(wanted, fullHeight)
    readonly property int compactNeed: need(wanted, compactHeight)

    function need(items, itemHeight) {
        return items > 0 ? items * itemHeight + (items - 1) * gap : 0
    }

    // What fits in `room`: how many pins show, whether More does, whether
    // the items go without their names, and whether they're tall enough for
    // names on two lines (only when `wraps`, a name needing them).
    function fit(room, pinned, others, wraps) {
        const items = pinned + (others ? 1 : 0)
        if (items === 0)
            return { pins: 0, more: false, compact: false, tall: false }
        if (wraps && need(items, tallHeight) <= room)
            return { pins: pinned, more: others, compact: false, tall: true }
        if (need(items, fullHeight) <= room)
            return { pins: pinned, more: others, compact: false, tall: false }
        if (need(items, compactHeight) <= room)
            return { pins: pinned, more: others, compact: true, tall: false }
        // Not all of them: one place goes to More, which holds the rest.
        const slots = Math.floor((room + gap) / (compactHeight + gap))
        if (slots <= 0)
            return { pins: 0, more: false, compact: true, tall: false }
        return { pins: Math.min(pinned, slots - 1), more: true, compact: true, tall: false }
    }

    // Where the item at `index` goes while the one at `from` is dragged over
    // place `to`: the others make room.
    function slotDuringDrag(index, from, to) {
        if (from < 0 || index === from)
            return index
        if (from < to && index > from && index <= to)
            return index - 1
        if (from > to && index >= to && index < from)
            return index + 1
        return index
    }

    // The place a dragged item lands on, from how far down it is.
    function dropIndex(y, count) {
        return Math.max(0, Math.min(count - 1, Math.round(y / pitch)))
    }

    readonly property var fitted: fit(height, pinnedIds.length, hasOthers, namesWrap)
    readonly property bool compact: fitted.compact
    readonly property bool twoLines: fitted.tall
    readonly property int itemHeight: compact ? compactHeight : (twoLines ? tallHeight : fullHeight)
    readonly property int pitch: itemHeight + gap
    readonly property var shownIds: pinnedIds.slice(0, fitted.pins)
    // Pinned but out of room: at the top of More's list.
    readonly property var foldedIds: pinnedIds.slice(fitted.pins)
    // Read again only when the list itself changes: the rows bump the
    // device list's revision often (a new round-trip time), and a new list
    // would build the items again, losing hover, focus and a drag.
    readonly property string shownKey: shownIds.join("\n")
    // The items stay as the devices change places; one that's new comes in.
    SyncModel { id: listed }
    property bool filled: false
    function syncPins() { listed.sync(shownKey.length > 0 ? shownKey.split("\n").map(id => ({ id: id })) : []) }
    onShownKeyChanged: syncPins()
    Component.onCompleted: {
        syncPins()
        filled = true
    }
    readonly property int shownCount: fitted.pins
    readonly property int itemCount: shownCount + (fitted.more ? 1 : 0)
    // Goes up when a device's row changes in place, such as one connecting:
    // the list's revision counts only names, and rows that come, go or move.
    property int rowChanges: 0
    Connections {
        target: DeviceList
        function onDataChanged() { stack.rowChanges++ }
    }
    function isOnline(row) {
        return rowChanges >= 0 && DeviceList.revision >= 0 && row >= 0 && Boolean(DeviceList.roleAt(row, "online"))
    }

    // From the bottom, just above the pair button.
    readonly property real contentTop: height - need(itemCount, itemHeight)

    readonly property string currentId: DeviceList.count > 0 && DeviceList.revision >= 0
        ? DeviceList.deviceIdAt(currentIndex) : ""
    // More shows the device the pages show when that isn't a pin in sight,
    // so the rail always says which device it is.
    readonly property bool moreShowsDevice: fitted.more && currentId.length > 0 && shownIds.indexOf(currentId) < 0
    readonly property int moreBadge: {
        let total = 0
        for (const id in badges) {
            if (id !== currentId && shownIds.indexOf(id) < 0)
                total += badges[id]
        }
        return total
    }

    // The item being dragged (its place in shownIds) and how far down it is.
    property int dragFrom: -1
    property real dragY: 0
    property real dragGrab: 0
    readonly property int dragTo: dragFrom < 0 ? -1 : dropIndex(dragY, shownCount)

    function move(deviceId, to) {
        Preferences.moveRailDevice(deviceId, to)
    }

    // A move asked for by an item itself: once its key or mouse handler has
    // returned, since the move builds the items again. Keyboard focus follows it.
    function moveSoon(deviceId, to, keepFocus) {
        Qt.callLater(() => {
            stack.move(deviceId, to)
            if (keepFocus)
                Qt.callLater(() => stack.focusDevice(deviceId))
        })
    }

    // Puts keyboard focus back on a device after its item was built again,
    // or on what's nearest when it's gone from here.
    function focusDevice(deviceId) {
        for (let i = 0; i < pins.count; ++i) {
            const it = pins.itemAt(i)
            if (it && it.deviceId === deviceId) {
                it.forceActiveFocus(Qt.TabFocusReason)
                return
            }
        }
        if (moreItem.visible) {
            moreItem.forceActiveFocus(Qt.TabFocusReason)
        } else if (pins.count > 0 && pins.itemAt(0)) {
            pins.itemAt(0).forceActiveFocus(Qt.TabFocusReason)
        } else {
            stack.focusReleased()
        }
    }

    property string menuDeviceId: ""
    property bool menuByKeyboard: false

    // A device's menu: move or unpin a pin, pin the device More stands for.
    function menuEntries(deviceId) {
        const at = shownIds.indexOf(deviceId)
        const entries = []
        if (at >= 0) {
            if (at > 0)
                entries.push({ key: "up", label: qsTr("Move up"), icon: Icons.chevronUp })
            if (at < shownCount - 1)
                entries.push({ key: "down", label: qsTr("Move down"), icon: Icons.chevronDown })
            entries.push({ key: "unpin", label: qsTr("Unpin from the sidebar"), icon: Icons.pin })
        } else if (pinnedIds.indexOf(deviceId) >= 0) {
            entries.push({ key: "unpin", label: qsTr("Unpin from the sidebar"), icon: Icons.pin })
        } else if (deviceId.length > 0 && pinnedIds.length < Preferences.maxRailDevices()) {
            entries.push({ key: "pin", label: qsTr("Pin to the sidebar"), icon: Icons.pin })
        }
        return entries
    }

    function openMenu(source, x, y, deviceId, byKeyboard) {
        const entries = menuEntries(deviceId)
        if (entries.length === 0)
            return
        menuDeviceId = deviceId
        menuByKeyboard = byKeyboard
        menu.openAt(source, x, y, entries, byKeyboard)
    }

    function act(key, deviceId) {
        const at = shownIds.indexOf(deviceId)
        if (key === "up" && at > 0)
            move(deviceId, at - 1)
        else if (key === "down" && at >= 0 && at < shownCount - 1)
            move(deviceId, at + 1)
        else if (key === "unpin")
            Preferences.setRailPinned(deviceId, false)
        else if (key === "pin")
            Preferences.setRailPinned(deviceId, true)
    }

    Repeater {
        id: pins
        model: listed
        delegate: RailDevice {
            id: pin
            required property string rid
            required property int index
            readonly property string modelData: rid
            readonly property int row: DeviceList.revision >= 0 ? DeviceList.rowOf(modelData) : -1
            readonly property bool dragged: stack.dragFrom === index
            objectName: "railPin_" + index
            anchors.horizontalCenter: parent.horizontalCenter
            // From the bottom, so one that comes or goes has the others make room.
            y: dragged ? stack.contentTop + stack.dragY : stack.height + stack.gap + place.y
            z: dragged ? 2 : 1
            RailPlace {
                id: place
                item: pin
                slot: stack.slotDuringDrag(pin.index, stack.dragFrom, stack.dragTo) - stack.itemCount
                pitch: stack.pitch
                held: pin.dragged
                heldAt: stack.dragY - stack.itemCount * stack.pitch
                fresh: stack.filled
            }
            deviceId: modelData
            // Read through the revision: a rename or a status change keeps the row.
            name: DeviceList.revision >= 0 && row >= 0 ? DeviceList.deviceNameAt(row) : ""
            kind: DeviceList.revision >= 0 && row >= 0 ? String(DeviceList.roleAt(row, "kind") || "") : ""
            online: stack.isOnline(row)
            selected: row >= 0 && row === stack.currentIndex
            badge: selected ? 0 : (stack.badges[modelData] || 0)
            compact: stack.compact
            twoLines: stack.twoLines
            movable: stack.shownCount > 1
            lifted: dragged
            active: menu.opened && stack.menuDeviceId === modelData
            onActivated: if (row >= 0) stack.picked(row)
            onMenuRequested: (x, y, byKeyboard) => stack.openMenu(pin, x, y, modelData, byKeyboard)
            onMoveRequested: (by) => {
                const to = index + by
                if (to < 0 || to >= stack.shownCount)
                    return
                stack.moveSoon(modelData, to, true)
            }
            onDragStarted: (scenePos) => {
                const at = stack.mapFromItem(null, scenePos.x, scenePos.y)
                stack.dragGrab = at.y - (stack.contentTop + index * stack.pitch)
                stack.dragY = index * stack.pitch
                stack.dragFrom = index
            }
            onDragMoved: (scenePos) => {
                const at = stack.mapFromItem(null, scenePos.x, scenePos.y)
                const maxY = (stack.shownCount - 1) * stack.pitch
                stack.dragY = Math.max(0, Math.min(maxY, at.y - stack.dragGrab - stack.contentTop))
            }
            onDragFinished: (scenePos) => {
                const at = stack.mapFromItem(null, scenePos.x, scenePos.y)
                const top = stack.contentTop - stack.pitch / 2
                const bottom = stack.contentTop + stack.shownCount * stack.pitch + stack.pitch / 2
                // Let go away from the pins: nothing moves. Unpinning is in the menu.
                const inside = at.x >= 0 && at.x <= stack.width && at.y >= top && at.y <= bottom
                const from = stack.dragFrom
                const to = stack.dragTo
                stack.dragFrom = -1
                if (inside && to >= 0 && to !== from)
                    stack.moveSoon(modelData, to, false)
            }
            onDragCancelled: stack.dragFrom = -1
        }
    }

    RailDevice {
        id: moreItem
        objectName: "railMore"
        visible: stack.fitted.more
        anchors.horizontalCenter: parent.horizontalCenter
        y: stack.contentTop + stack.shownCount * stack.pitch
        more: true
        showsDevice: stack.moreShowsDevice
        deviceId: showsDevice ? stack.currentId : ""
        name: showsDevice && DeviceList.revision >= 0 ? DeviceList.deviceNameAt(stack.currentIndex) : ""
        kind: showsDevice && DeviceList.revision >= 0 ? String(DeviceList.roleAt(stack.currentIndex, "kind") || "") : ""
        online: showsDevice && stack.isOnline(stack.currentIndex)
        selected: showsDevice
        badge: stack.moreBadge
        compact: stack.compact
        twoLines: stack.twoLines
        active: stack.menuOpen || (menu.opened && stack.menuDeviceId === deviceId && showsDevice)
        onActivated: stack.moreRequested()
        onMenuRequested: (x, y, byKeyboard) => {
            if (moreItem.showsDevice)
                stack.openMenu(moreItem, x, y, stack.currentId, byKeyboard)
        }
    }

    // Measures names as the items' labels draw them, at the bolder weight a
    // selected one takes, so selecting a device doesn't change the fit.
    Txt {
        id: nameProbe
        visible: false
        role: "caption"
        weight: Theme.graphite || Theme.fluent ? 400 : 600
    }
    FontMetrics {
        id: nameMetrics
        font: nameProbe.font
    }

    // Over the whole window, as the pages' own menus are, and tracked in
    // ModalStack so page-level Escape shortcuts stand down while it's open.
    ModalLayer {
        id: menuLayer
        parent: stack.Window.contentItem ? stack.Window.contentItem : stack
        anchors.fill: parent
        z: 70
        visible: menu.shown
        modalActive: menu.opened && visible
        initialFocus: menu
        closesWhenCovered: true
        onCoveredByModal: menu.close()

        ContextMenu {
            id: menu
            objectName: "railMenu"
            onChosen: (key) => stack.act(key, stack.menuDeviceId)
            onOpenedChanged: {
                if (!opened && stack.menuByKeyboard) {
                    const id = stack.menuDeviceId
                    stack.menuByKeyboard = false
                    Qt.callLater(() => stack.focusDevice(id))
                }
            }
        }
    }
}
