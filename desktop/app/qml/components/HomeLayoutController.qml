// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// One phone's Home as the user arranged it (#476): the saved layout, edit
// mode, a card picked up from the keyboard, and the menu items, keys and
// announcements that change it. The rules themselves are in Rust
// (home_layout.rs); every change goes through Preferences, so the page never
// edits the layout by hand.
QtObject {
    id: ctl

    property string deviceId
    property string deviceName
    property string deviceKind: "phone"
    // How many columns show, set by the grid from its width.
    property int lanes: 1
    property bool editing: false
    // Cards with nothing to show right now (Now playing when nothing plays,
    // LocalSend with nobody near), by ID. They take no space outside edit mode.
    property var idle: ({})

    // A card picked up from the keyboard, and the layout it would make.
    property string picked: ""
    property var preview: null
    property string pickedFrom: ""
    // The card whose "…" menu is open, while it is (the page sets it).
    property string menuCard: ""

    readonly property var catalog: parse(Preferences.homeCatalog(), ({ cards: [], default: { columns: 2, weights: {}, cards: [] } }))
    readonly property var saved: Preferences.homeLayoutRevision >= 0 && deviceId.length > 0
        ? parse(Preferences.homeLayout(deviceId), catalog.default)
        : catalog.default
    readonly property var layout: preview !== null ? preview : saved

    // Something to say on the toast, and what its Undo puts back:
    // "step" (the last change) or "session" (everything since Customize).
    signal toast(string message, string undo)
    // A polite announcement for screen readers.
    signal announce(string message)
    // The card's "…" menu, at a point in `source`.
    signal menuRequested(string cardId, Item source, real x, real y, bool fromKeyboard)
    signal chooseRequested(string cardId)
    signal galleryRequested()
    // Focus goes to a card (after a move, or Tab in edit mode).
    signal focusRequested(string cardId)

    // A card says whether it has anything to show right now.
    function setIdle(id, value) {
        if ((idle[id] === true) === value)
            return
        const next = Object.assign({}, idle)
        next[id] = value
        idle = next
    }

    function parse(text, fallback) {
        try {
            return text && text.length > 0 ? JSON.parse(text) : fallback
        } catch (e) {
            return fallback
        }
    }

    function spec(id) {
        const cards = catalog.cards || []
        for (let i = 0; i < cards.length; i++) {
            if (cards[i].id === id)
                return cards[i]
        }
        return ({ id: id, sizes: ["m"], wide: false, hideable: false, autoHide: false, items: [] })
    }
    function card(id) {
        const cards = layout.cards || []
        for (let i = 0; i < cards.length; i++) {
            if (cards[i].id === id)
                return cards[i]
        }
        return null
    }
    function sizeOf(id) {
        const c = card(id)
        return c ? c.size : "m"
    }
    function itemsOf(id) {
        const c = card(id)
        if (c && c.items && c.items.length > 0)
            return c.items
        const d = defaultCard(id)
        return d && d.items ? d.items : []
    }
    function defaultCard(id) {
        const cards = (catalog.default && catalog.default.cards) || []
        for (let i = 0; i < cards.length; i++) {
            if (cards[i].id === id)
                return cards[i]
        }
        return null
    }

    // Now playing sits inside the phone card while that card shows the
    // phone's picture and details (Medium, Large): on its right, or under the
    // details when it's narrow. Its own card then stays out of the grid, Add
    // cards and the menus; its saved place and settings are kept, and come
    // back when the phone card is Small (one row).
    function foldedIn(l, id) {
        if (id !== "nowPlaying")
            return false
        const d = (l.cards || []).find(c => c.id === "device")
        return d !== undefined && d.hidden !== true && d.size !== "s"
    }
    function folded(id) {
        return foldedIn(layout, id)
    }
    readonly property bool playerInDevice: foldedIn(layout, "nowPlaying")

    // Whether a card takes space: on Home, not inside another card, and
    // (outside edit mode) with something to show. In edit mode an idle card
    // shows as a faded ghost.
    function shownIn(l, c) {
        return !c.hidden && !foldedIn(l, c.id) && (editing || !(idle[c.id] === true))
    }
    function isShown(c) {
        return shownIn(layout, c)
    }
    // The shown cards, in reading order.
    function shownCards() {
        return (layout.cards || []).filter(c => isShown(c))
    }
    // What a layout looks like on screen: the cards in each band and column,
    // top to bottom.
    function look(l) {
        const shown = (l.cards || []).filter(c => shownIn(l, c))
        const firstLane = shown.findIndex(c => !c.wide)
        const places = ({})
        shown.forEach((c, i) => {
            const at = !c.wide ? "lane" + Math.min(c.lane || 0, Math.max(1, lanes) - 1)
                : (firstLane < 0 || i < firstLane ? "top" : "bottom")
            places[at] = (places[at] || []).concat([c.id])
        })
        return JSON.stringify(Object.keys(places).sort().map(k => [k, places[k]]))
    }
    // The layout (as text) after moving `id` one step that shows: a step past
    // a card that isn't on screen (Now playing inside the phone card, a card
    // with nothing to show) changes nothing you can see, so it takes the next
    // step too. "" when it can't move.
    function stepped(text, id, dir) {
        const before = look(parse(text, ({ cards: [] })))
        const op = JSON.stringify({ op: "move", card: id, dir: dir, lanes: lanes })
        let next = text
        for (let guard = 0; guard < 64; guard++) {
            next = Preferences.previewHomeLayout(next, op)
            if (next.length === 0)
                return ""
            if (look(parse(next, ({ cards: [] }))) !== before)
                return next
        }
        return ""
    }
    function laneOf(c) {
        return Math.min(c.lane || 0, Math.max(1, lanes) - 1)
    }
    // Where a shown card is: its band ("top", "lanes", "bottom"), its column,
    // and its position among the cards there (1-based).
    function position(id) {
        const shown = shownCards()
        const firstLane = shown.findIndex(c => !c.wide)
        const bandOf = (c, i) => !c.wide ? "lanes" : (firstLane < 0 || i < firstLane ? "top" : "bottom")
        const at = shown.findIndex(c => c.id === id)
        if (at < 0)
            return ({ band: "", lane: 0, index: 0, count: 0 })
        const me = shown[at]
        const band = bandOf(me, at)
        const peers = shown.filter((c, i) => bandOf(c, i) === band && (band !== "lanes" || laneOf(c) === laneOf(me)))
        return ({ band: band, lane: band === "lanes" ? laneOf(me) : 0, index: peers.indexOf(me) + 1, count: peers.length })
    }
    function where(id) {
        const p = position(id)
        if (p.band === "top")
            return qsTr("wide, above the columns, %1 of %2").arg(p.index).arg(p.count)
        if (p.band === "bottom")
            return qsTr("wide, below the columns, %1 of %2").arg(p.index).arg(p.count)
        return qsTr("column %1, position %2 of %3").arg(p.lane + 1).arg(p.index).arg(p.count)
    }
    function accessibleName(id) {
        return qsTr("%1, %2, %3").arg(title(id)).arg(where(id)).arg(sizeName(sizeOf(id)).toLocaleLowerCase())
    }

    function title(id) {
        switch (id) {
        case "device": return deviceKind === "tablet" ? qsTr("Tablet") : qsTr("Phone")
        case "nowPlaying": return qsTr("Now playing")
        case "quickActions": return qsTr("Quick actions")
        case "phoneControls": return qsTr("Phone controls")
        case "typeOnPhone": return qsTr("Type on phone")
        case "notifications": return qsTr("Notifications")
        case "chat": return qsTr("Chat")
        case "timeline": return qsTr("Timeline")
        case "localSend": return qsTr("LocalSend nearby")
        }
        return id
    }
    function description(id) {
        switch (id) {
        case "device": return qsTr("Your phone, its battery and connection.")
        case "nowPlaying": return qsTr("What plays on the phone or this PC, with controls.")
        case "quickActions": return qsTr("Mirror, send files, clipboard, find phone, camera and webcam.")
        case "phoneControls": return qsTr("Do Not Disturb, Wi‑Fi, Bluetooth, sound and more.")
        case "typeOnPhone": return qsTr("Type into the phone's text boxes from this keyboard.")
        case "notifications": return qsTr("The phone's latest notifications.")
        case "chat": return qsTr("Notes and files between this PC and the phone.")
        case "timeline": return qsTr("What moved between your devices lately.")
        case "localSend": return qsTr("Devices running LocalSend on your Wi‑Fi. Shows while one is near.")
        }
        return ""
    }
    function sizeName(size) {
        return size === "s" ? qsTr("Small") : size === "l" ? qsTr("Large") : qsTr("Medium")
    }
    // What a size shows, for the menu ("Large · 8 notifications").
    function sizeDetail(id, size) {
        switch (id) {
        case "device":
            return size === "s" ? qsTr("one row") : size === "l" ? qsTr("with signal and battery") : qsTr("picture and details")
        case "nowPlaying":
            return size === "s" ? qsTr("mini player") : size === "l" ? qsTr("large artwork") : qsTr("artwork and controls")
        case "quickActions":
            return size === "s" ? qsTr("icons with names") : size === "l" ? qsTr("tiles with extra actions") : qsTr("tiles")
        case "phoneControls":
            return size === "s" ? qsTr("toggles only") : size === "l" ? qsTr("with sound and display") : qsTr("toggles and switches")
        case "typeOnPhone":
            return size === "s" ? qsTr("one row") : qsTr("with what you sent")
        case "notifications":
            return qsTr("%n notification(s)", "", countFor(id, size))
        case "chat":
            return size === "s" ? qsTr("one row") : size === "l" ? qsTr("3 latest notes") : qsTr("latest note")
        case "timeline":
            return qsTr("%n item(s)", "", countFor(id, size))
        case "localSend":
            return qsTr("nearby devices")
        }
        return ""
    }
    // How many rows a list card shows at a size.
    function countFor(id, size) {
        if (id === "notifications" || id === "timeline")
            return size === "s" ? 3 : size === "l" ? 8 : 5
        if (id === "chat")
            return size === "l" ? 3 : 1
        return 0
    }
    function itemName(id, item) {
        switch (item) {
        case "mirror": return qsTr("Mirror screen")
        case "sendFiles": return qsTr("Send files")
        case "sendClipboard": return qsTr("Send clipboard")
        case "findPhone": return qsTr("Find phone")
        case "continuity": return qsTr("Continuity Camera")
        case "webcam": return qsTr("Phone as webcam")
        case "openApp": return qsTr("Open an app")
        case "sendFolder": return qsTr("Send a folder")
        case "dnd": return qsTr("Do Not Disturb")
        case "torch": return qsTr("Flashlight")
        case "wifi": return qsTr("Wi‑Fi")
        case "bt": return qsTr("Bluetooth")
        case "loc": return qsTr("Location")
        case "hotspot": return qsTr("Instant Hotspot")
        case "speaker": return qsTr("Phone as speaker")
        case "playOnPhone": return qsTr("Play on phone")
        case "phoneSound": return qsTr("Phone sound on this PC")
        }
        return item
    }

    // ---- Changes ----

    function commit(op) {
        if (picked.length > 0 || deviceId.length === 0)
            return false
        return Preferences.changeHomeLayout(deviceId, JSON.stringify(op))
    }
    function moveCard(id, dir) {
        if (picked.length > 0 || deviceId.length === 0)
            return
        const text = JSON.stringify(layout)
        const next = stepped(text, id, dir)
        if (next.length === 0)
            return
        // One step is the move itself; past a card that isn't on screen, the
        // steps are saved together, as one undo step.
        const op = { op: "move", card: id, dir: dir, lanes: lanes }
        const once = next === Preferences.previewHomeLayout(text, JSON.stringify(op))
        if (once ? commit(op) : Preferences.setHomeLayout(deviceId, next)) {
            announce(qsTr("%1 moved: %2").arg(title(id)).arg(where(id)))
            focusRequested(id)
        }
    }
    // To another column, at the same position or its end: one undo step.
    function moveToLane(id, lane) {
        const c = card(id)
        if (!c || c.wide || picked.length > 0)
            return
        let text = JSON.stringify(layout)
        let from = laneOf(c)
        while (from !== lane) {
            const dir = lane > from ? "right" : "left"
            const next = Preferences.previewHomeLayout(text, JSON.stringify({ op: "move", card: id, dir: dir, lanes: lanes }))
            if (next.length === 0)
                return
            text = next
            from += lane > from ? 1 : -1
        }
        if (Preferences.setHomeLayout(deviceId, text)) {
            announce(qsTr("%1 moved: %2").arg(title(id)).arg(where(id)))
            focusRequested(id)
        }
    }
    function setSize(id, size) {
        if (commit({ op: "setSize", card: id, size: size }))
            announce(qsTr("%1: %2, %3").arg(title(id)).arg(sizeName(size)).arg(sizeDetail(id, size)))
    }
    function stepSize(id, by) {
        if (commit({ op: "stepSize", card: id, by: by })) {
            const size = sizeOf(id)
            announce(qsTr("%1: %2, %3").arg(title(id)).arg(sizeName(size)).arg(sizeDetail(id, size)))
        }
    }
    function toggleWide(id) {
        const c = card(id)
        if (!c || !spec(id).wide)
            return
        if (commit({ op: "setWide", card: id, on: !c.wide })) {
            announce(qsTr("%1: %2").arg(title(id)).arg(where(id)))
            focusRequested(id)
        }
    }
    function hide(id) {
        if (commit({ op: "hide", card: id })) {
            toast(qsTr("%1 hidden").arg(title(id)), "step")
            announce(qsTr("%1 hidden").arg(title(id)))
        }
    }
    // Back on Home, at the end of `lane` (the shortest column, from the grid).
    function show(id, lane) {
        if (commit({ op: "show", card: id, lane: Math.max(0, lane) })) {
            announce(qsTr("%1 added: %2").arg(title(id)).arg(where(id)))
            return true
        }
        return false
    }
    function setAutoHide(id, on) {
        if (commit({ op: "setAutoHide", card: id, on: on }))
            announce(on ? qsTr("Hides when nothing plays") : qsTr("Shows when nothing plays"))
    }
    function setItems(id, items) {
        return commit({ op: "setItems", card: id, items: items })
    }
    function reset() {
        if (Preferences.resetHomeLayout(deviceId)) {
            toast(qsTr("Home reset"), "step")
            announce(qsTr("Home reset"))
        }
    }
    function undo() {
        if (Preferences.undoHomeLayout(deviceId))
            announce(qsTr("Undone"))
    }
    function redo() {
        if (Preferences.redoHomeLayout(deviceId))
            announce(qsTr("Redone"))
    }
    function undoToast(kind) {
        if (kind === "session")
            Preferences.revertHomeEdit(deviceId)
        else
            Preferences.undoHomeLayout(deviceId)
    }
    function useForAll(otherIds) {
        Preferences.useHomeLayoutForAll(deviceId, JSON.stringify(otherIds))
        announce(qsTr("Every phone uses this Home"))
    }

    // ---- Edit mode ----

    function startEditing() {
        if (editing || deviceId.length === 0)
            return
        Preferences.beginHomeEdit(deviceId)
        editing = true
        announce(qsTr("Customizing Home. Tab to a card, then Space to pick it up."))
    }
    function finishEditing() {
        if (!editing)
            return
        cancelPick()
        editing = false
        if (Preferences.endHomeEdit(deviceId))
            toast(qsTr("Home layout saved"), "session")
    }
    function toggleEditing() {
        if (editing)
            finishEditing()
        else
            startEditing()
    }

    // ---- Keyboard pickup ----

    function pickUp(id) {
        if (!editing || !card(id))
            return
        picked = id
        pickedFrom = JSON.stringify(saved)
        preview = saved
        announce(qsTr("%1, picked up. %2. Arrows move, Space drops, Escape cancels.").arg(title(id)).arg(where(id)))
    }
    function movePicked(dir) {
        if (picked.length === 0)
            return
        const next = stepped(JSON.stringify(preview), picked, dir)
        if (next.length === 0)
            return
        preview = parse(next, preview)
        announce(where(picked))
    }
    function dropPicked() {
        if (picked.length === 0)
            return
        const id = picked
        const text = JSON.stringify(preview)
        const changed = text !== pickedFrom
        picked = ""
        preview = null
        if (changed)
            Preferences.setHomeLayout(deviceId, text)
        announce(qsTr("%1 dropped: %2").arg(title(id)).arg(where(id)))
        focusRequested(id)
    }
    function cancelPick() {
        if (picked.length === 0)
            return
        const id = picked
        picked = ""
        preview = null
        announce(qsTr("Move cancelled"))
        focusRequested(id)
    }

    // ---- The "…" menu ----

    // Entries for ContextMenu: { key, label, icon, checked, enabled, hint } or { separator: true }.
    function menuEntries(id) {
        const c = card(id)
        if (!c || folded(id))
            return []
        const s = spec(id)
        const entries = []
        const text = JSON.stringify(layout)
        entries.push({ key: "up", label: qsTr("Move up"), icon: Icons.arrowUp, hint: qsTr("Alt+Up"),
                       enabled: stepped(text, id, "up").length > 0 })
        entries.push({ key: "down", label: qsTr("Move down"), icon: Icons.arrowDown, hint: qsTr("Alt+Down"),
                       enabled: stepped(text, id, "down").length > 0 })
        if (!c.wide && lanes > 1) {
            for (let lane = 0; lane < lanes; lane++) {
                if (lane !== laneOf(c))
                    entries.push({ key: "lane:" + lane, label: qsTr("Move to column %1").arg(lane + 1), icon: Icons.columns })
            }
        }
        if (s.sizes.length > 1) {
            entries.push({ separator: true })
            for (let i = 0; i < s.sizes.length; i++) {
                const size = s.sizes[i]
                entries.push({ key: "size:" + size, checked: c.size === size,
                               label: qsTr("%1 · %2").arg(sizeName(size)).arg(sizeDetail(id, size)) })
            }
        }
        if (s.wide)
            entries.push({ key: "wide", label: qsTr("Wide, across all columns"), checked: c.wide === true, hint: "W" })
        if (s.autoHide)
            entries.push({ key: "autoHide", label: qsTr("Hide when nothing plays"), checked: c.autoHide === true })
        if (s.items && s.items.length > 0)
            entries.push({ key: "choose", label: qsTr("Choose what it shows…"), icon: Icons.listBullets })
        entries.push({ separator: true })
        if (s.hideable)
            entries.push({ key: "hide", label: qsTr("Hide from Home"), icon: Icons.eyeOff, hint: qsTr("Del") })
        if (!editing)
            entries.push({ key: "customize", label: qsTr("Customize Home…"), icon: Icons.edit, hint: "Ctrl+E" })
        return entries
    }
    function runMenu(id, key) {
        if (key === "up" || key === "down")
            moveCard(id, key)
        else if (key.startsWith("lane:"))
            moveToLane(id, Number(key.slice(5)))
        else if (key.startsWith("size:"))
            setSize(id, key.slice(5))
        else if (key === "wide")
            toggleWide(id)
        else if (key === "autoHide")
            setAutoHide(id, !(card(id) && card(id).autoHide === true))
        else if (key === "choose")
            chooseRequested(id)
        else if (key === "hide")
            hide(id)
        else if (key === "customize")
            startEditing()
    }

    // ---- Keys on a card ----

    // Whether the card took the key. Outside edit mode only the menu keys.
    function handleKey(id, event, source) {
        const menuKey = event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier))
        if (menuKey) {
            menuRequested(id, source, Math.max(0, source.width - 280), 40, true)
            return true
        }
        if (!editing)
            return false
        if (picked === id) {
            switch (event.key) {
            case Qt.Key_Up: movePicked("up"); return true
            case Qt.Key_Down: movePicked("down"); return true
            case Qt.Key_Left: movePicked("left"); return true
            case Qt.Key_Right: movePicked("right"); return true
            case Qt.Key_Space:
            case Qt.Key_Return:
            case Qt.Key_Enter: dropPicked(); return true
            case Qt.Key_Escape: cancelPick(); return true
            }
            return true
        }
        if (picked.length > 0)
            return false
        const alt = (event.modifiers & Qt.AltModifier) !== 0
        const plain = (event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier)) === 0
        if (alt) {
            switch (event.key) {
            case Qt.Key_Up: moveCard(id, "up"); return true
            case Qt.Key_Down: moveCard(id, "down"); return true
            case Qt.Key_Left: moveCard(id, "left"); return true
            case Qt.Key_Right: moveCard(id, "right"); return true
            }
            return false
        }
        if (!plain)
            return false
        switch (event.key) {
        case Qt.Key_Space:
        case Qt.Key_Return:
        case Qt.Key_Enter: pickUp(id); return true
        case Qt.Key_BracketLeft:
        case Qt.Key_Minus: stepSize(id, -1); return true
        case Qt.Key_BracketRight:
        case Qt.Key_Plus:
        case Qt.Key_Equal: stepSize(id, 1); return true
        case Qt.Key_W: toggleWide(id); return true
        case Qt.Key_Delete: hide(id); return true
        }
        return false
    }
}
