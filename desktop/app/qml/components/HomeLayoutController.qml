// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// One phone's Home as the user arranged it (#476): the saved layout, edit
// mode, a card picked up from the keyboard, and the menu items, keys and
// announcements that change it. Cards sit on a grid of columns (free-form):
// each starts at a column and spans any number of them, in an order that
// stacks each card under the lowest one already in its columns. Rust
// (home_layout.rs) keeps the layout: it reads, checks and saves every
// change, so the page never writes it by hand.
QtObject {
    id: ctl

    property string deviceId
    property string deviceName
    property string deviceKind: "phone"
    // Set by the grid from its width: the fewest columns a card takes to be
    // wide enough, and whether Home is down to one column.
    property int minSpan: 1
    property bool stacked: false
    // Set by the grid: a card is being dragged or resized.
    property bool holding: false
    // Set by the grid: the shown cards' IDs top to bottom, left to right.
    property var order: []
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
    readonly property int gridColumns: catalog.gridColumns ? catalog.gridColumns : 12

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
    // Not on Home: shown inside another card, or nothing for this phone.
    function folded(id) {
        return foldedIn(layout, id) || absent(id)
    }

    // The feature a card's item needs on the phone. Phone as speaker has none
    // of its own: it comes with the microphone.
    readonly property var itemFeatures: ({
        mirror: "mirroring.view", sendFiles: "files.send", sendFolder: "files.send",
        sendClipboard: "clipboard.pc_to_phone", findPhone: "device.find_phone",
        continuity: "camera.continuity", webcam: "camera.webcam", openApp: "mirroring.app_windows",
        dnd: "toggles.dnd", torch: "toggles.flashlight", wifi: "toggles.wifi", bt: "toggles.bluetooth",
        loc: "toggles.location", hotspot: "toggles.wifi",
        speaker: "media.phone_mic", phoneMic: "media.phone_mic", playOnPhone: "media.play_on_phone",
        phoneSound: "mirroring.sound"
    })
    function ruledOut(feature) {
        return AppController.capsRevision >= 0 && deviceId.length > 0 && feature !== undefined
            && Iphone.out(AppController.featureState(deviceId, feature))
    }
    // An item an iPhone can't do, or doesn't yet: it isn't shown or offered,
    // and stays chosen for the day it works.
    function itemAbsent(item) {
        return ruledOut(itemFeatures[item])
    }
    // A card with nothing to show for an iPhone: out of the grid, Add cards
    // and the menus, its saved place kept.
    function absent(id) {
        switch (id) {
        case "typeOnPhone": return ruledOut("mirroring.control")
        case "notifications": return ruledOut("notifications.mirror")
        case "call": return ruledOut("calls.alerts")
        case "phoneControls": return ruledOut("toggles.volume")
            && (spec(id).items || []).every(item => itemAbsent(item))
        }
        return false
    }
    readonly property bool playerInDevice: foldedIn(layout, "nowPlaying")

    // Whether a card takes space: on Home, not inside another card, and
    // (outside edit mode) with something to show. In edit mode an idle card
    // shows as a faded ghost.
    function shownIn(l, c) {
        return !c.hidden && !foldedIn(l, c.id) && !absent(c.id) && (editing || !(idle[c.id] === true))
    }
    function isShown(c) {
        return shownIn(layout, c)
    }
    // The shown cards, in reading order.
    function shownCards() {
        return (layout.cards || []).filter(c => isShown(c))
    }
    // Where a card shows on the grid, in columns: never narrower than
    // `minSpan`, moved in to fit, and every column when Home is one column.
    // Its saved columns stay as they are for a wider window.
    function spanOf(c) {
        if (stacked || !c)
            return ({ x: 0, w: gridColumns })
        const w = Math.max(minSpan, Math.min(gridColumns, c.w > 0 ? c.w : gridColumns))
        return ({ x: Math.max(0, Math.min(c.x || 0, gridColumns - w)), w: w })
    }
    // Outside Customize the columns no card uses close up, so hiding the
    // last card on one side leaves no blank strip (pederbe, #1622). This
    // counts the used columns before each grid line; a card across all of
    // them stretches over the result. Customize keeps every column, to put a
    // card back into.
    readonly property var displayLines: {
        const used = Array(gridColumns).fill(editing)
        for (const c of shownCards()) {
            const s = spanOf(c)
            if (s.w < gridColumns)
                used.fill(true, s.x, s.x + s.w)
        }
        const lines = [0]
        for (const occupied of used)
            lines.push(lines[lines.length - 1] + (occupied ? 1 : 0))
        return lines
    }
    readonly property int displayColumns: displayLines[gridColumns] || gridColumns
    function displaySpanOf(c) {
        const s = spanOf(c)
        if (s.w === gridColumns)
            return ({ x: 0, w: displayColumns })
        return ({ x: displayLines[s.x], w: s.w })
    }
    // A shown card's place in reading order (1-based) and how many show.
    function position(id) {
        const shown = shownCards().map(c => c.id)
        const read = order.filter(o => shown.indexOf(o) >= 0)
        const ids = read.length === shown.length ? read : shown
        return ({ index: ids.indexOf(id) + 1, count: ids.length })
    }
    function where(id) {
        const p = position(id)
        if (p.index === 0)
            return ""
        if (stacked)
            return qsTr("position %1 of %2").arg(p.index).arg(p.count)
        const s = displaySpanOf(card(id))
        if (s.w === displayColumns)
            return qsTr("full width, %1 of %2").arg(p.index).arg(p.count)
        if (s.w === 1)
            return qsTr("column %1, %2 of %3").arg(s.x + 1).arg(p.index).arg(p.count)
        return qsTr("columns %1 to %2, %3 of %4").arg(s.x + 1).arg(s.x + s.w).arg(p.index).arg(p.count)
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
        case "call": return qsTr("Call")
        case "webcam": return qsTr("Webcam")
        case "transfers": return qsTr("Transfers")
        }
        return id
    }
    function description(id) {
        switch (id) {
        case "device": return qsTr("Your phone, its battery and connection.")
        case "nowPlaying": return qsTr("What plays on the phone or this PC, with controls.")
        case "quickActions":
            if (itemAbsent("mirror"))
                return qsTr("Send files and the clipboard, and find your phone.")
            return qsTr("Mirror, send files, clipboard, find phone, camera and webcam.")
        case "phoneControls": return qsTr("Do Not Disturb, Wi‑Fi, Bluetooth, sound and more.")
        case "typeOnPhone": return qsTr("Type into the phone's text boxes from this keyboard.")
        case "notifications": return qsTr("The phone's latest notifications.")
        case "chat": return qsTr("Notes and files between this PC and the phone.")
        case "timeline": return qsTr("What moved between your devices lately.")
        case "localSend": return qsTr("Devices running LocalSend on your Wi‑Fi. Shows while one is near.")
        }
        return ""
    }
    // What a resize makes ("Large · 7 columns").
    function resizeText(columns, size) {
        return qsTr("%1 · %2").arg(sizeName(size)).arg(columns === 1 ? qsTr("1 column") : qsTr("%n columns", "", columns))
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
            return size === "s" ? qsTr("toggles only") : size === "l" ? qsTr("with sound and display") : qsTr("toggles and phone sound volume")
        case "typeOnPhone":
            return size === "s" ? qsTr("one row") : qsTr("with what you sent")
        case "notifications":
            return countFor(id, size) === 1 ? qsTr("1 notification") : qsTr("%n notifications", "", countFor(id, size))
        case "chat":
            return size === "s" ? qsTr("one row") : size === "l" ? qsTr("3 latest notes") : qsTr("latest note")
        case "timeline":
            return countFor(id, size) === 1 ? qsTr("1 item") : qsTr("%n items", "", countFor(id, size))
        case "localSend":
            return qsTr("nearby devices")
        case "webcam":
            return size === "s" ? qsTr("controls only") : qsTr("with the picture")
        case "transfers":
            return size === "s" ? qsTr("the latest %1").arg(countFor(id, size)) : qsTr("all of them")
        }
        return ""
    }
    // How many rows a list card shows at a size (-1: all of them).
    function countFor(id, size) {
        if (id === "notifications" || id === "timeline")
            return size === "s" ? 3 : size === "l" ? 8 : 5
        if (id === "chat")
            return size === "l" ? 3 : 1
        if (id === "transfers")
            return size === "s" ? 3 : -1
        return 0
    }
    function itemName(id, item) {
        switch (item) {
        case "mirror": return qsTr("Mirror screen")
        case "sendFiles": return qsTr("Send files")
        case "sendClipboard": return qsTr("Send clipboard")
        case "findPhone": return qsTr("Find phone")
        case "continuity": return qsTr("Take photo")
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
        case "phoneMic": return qsTranslate("SettingsPage", "Phone as microphone")
        }
        return item
    }

    // ---- Changes ----

    function commit(op) {
        if (picked.length > 0 || deviceId.length === 0)
            return false
        return Preferences.changeHomeLayout(deviceId, JSON.stringify(op))
    }
    // Saves a card's place: `t` is { index, x, w, size } (index in the
    // order once the card is taken out). One undo step.
    function place(id, t) {
        const op = { op: "place", card: id, index: t.index, x: t.x, w: t.w }
        if (t.size)
            op.size = t.size
        return commit(op)
    }
    // `l` with a card at `t`, as Rust's `place` makes it: for what a drag or
    // a picked-up card shows before it's dropped.
    function withPlace(l, id, t) {
        const cards = (l.cards || []).slice()
        const from = cards.findIndex(c => c.id === id)
        if (from < 0)
            return l
        const moved = Object.assign({}, cards[from])
        cards.splice(from, 1)
        moved.w = Math.max(1, Math.min(gridColumns, t.w))
        moved.x = Math.max(0, Math.min(t.x, gridColumns - moved.w))
        if (t.size)
            moved.size = t.size
        cards.splice(Math.max(0, Math.min(t.index, cards.length)), 0, moved)
        return Object.assign({}, l, { cards: cards })
    }
    function same(a, b) {
        return a.index === b.index && a.x === b.x && a.w === b.w && (a.size || "") === (b.size || "")
    }
    // Where one move step takes a card in `l`: Left and Right one column,
    // Up and Down past the nearest shown card before (or after) it that
    // shares a column, which is the one right above (or below) it. null
    // when it can't go that way.
    function stepTarget(l, id, dir) {
        const cards = l.cards || []
        const from = cards.findIndex(c => c.id === id)
        if (from < 0 || cards[from].hidden === true)
            return null
        const me = cards[from]
        const s = spanOf(me)
        const keep = { index: from, x: me.x || 0, w: me.w || gridColumns, size: me.size }
        if (dir === "left" || dir === "right") {
            const x = s.x + (dir === "left" ? -1 : 1)
            if (stacked || x < 0 || x + s.w > gridColumns)
                return null
            return Object.assign(keep, { x: x })
        }
        const shares = c => {
            const o = spanOf(c)
            return o.x < s.x + s.w && s.x < o.x + o.w
        }
        if (dir === "up") {
            for (let j = from - 1; j >= 0; j--) {
                if (shownIn(l, cards[j]) && shares(cards[j]))
                    return Object.assign(keep, { index: j })
            }
        } else {
            for (let j = from + 1; j < cards.length; j++) {
                if (shownIn(l, cards[j]) && shares(cards[j]))
                    return Object.assign(keep, { index: j })
            }
        }
        return null
    }
    // One resize step in `l`: Right a column wider (growing left at the
    // grid's edge), Left a column narrower (never below `minSpan`), Up and
    // Down a size smaller or larger. null when it can't.
    function resizeTarget(l, id, dir) {
        const cards = l.cards || []
        const from = cards.findIndex(c => c.id === id)
        if (from < 0 || cards[from].hidden === true)
            return null
        const me = cards[from]
        const s = spanOf(me)
        const keep = { index: from, x: me.x || 0, w: me.w || gridColumns, size: me.size }
        if (dir === "up" || dir === "down") {
            const sizes = spec(id).sizes || []
            const k = sizes.indexOf(me.size) + (dir === "down" ? 1 : -1)
            if (k < 0 || k >= sizes.length || sizes.indexOf(me.size) < 0)
                return null
            return Object.assign(keep, { size: sizes[k] })
        }
        if (stacked)
            return null
        if (dir === "right") {
            if (s.w >= gridColumns)
                return null
            return Object.assign(keep, { x: s.x + s.w < gridColumns ? s.x : s.x - 1, w: s.w + 1 })
        }
        if (s.w <= minSpan)
            return null
        return Object.assign(keep, { x: s.x, w: s.w - 1 })
    }
    function moveCard(id, dir) {
        if (picked.length > 0)
            return
        const t = stepTarget(layout, id, dir)
        if (t && place(id, t)) {
            announce(qsTr("%1 moved: %2").arg(title(id)).arg(where(id)))
            focusRequested(id)
        }
    }
    function resizeCard(id, dir) {
        if (picked.length > 0)
            return
        const t = resizeTarget(layout, id, dir)
        if (t && place(id, t)) {
            announce(qsTr("%1: %2").arg(title(id)).arg(resizeText(spanOf(card(id)).w, sizeOf(id))))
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
    function hide(id) {
        if (commit({ op: "hide", card: id })) {
            toast(qsTr("%1 hidden").arg(title(id)), "step")
            announce(qsTr("%1 hidden").arg(title(id)))
        }
    }
    // Back on Home, last in the order, starting at column `x` (where Home
    // is lowest for it, from the grid): it lands at the bottom there.
    function show(id, x) {
        if (commit({ op: "show", card: id, lane: 0, x: Math.max(0, x) })) {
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
        announce(qsTr("Customizing Home. Drag a card or its edges, or Tab to a card and use the arrow keys."))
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
        announce(qsTr("%1, picked up. %2. Arrows move, Shift+arrows resize, Space drops, Escape cancels.").arg(title(id)).arg(where(id)))
    }
    function movePicked(dir) {
        if (picked.length === 0)
            return
        const t = stepTarget(preview, picked, dir)
        if (!t)
            return
        preview = withPlace(preview, picked, t)
        announce(where(picked))
    }
    function resizePicked(dir) {
        if (picked.length === 0)
            return
        const t = resizeTarget(preview, picked, dir)
        if (!t)
            return
        preview = withPlace(preview, picked, t)
        announce(resizeText(spanOf(card(picked)).w, sizeOf(picked)))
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
        const step = dir => stepTarget(layout, id, dir) !== null
        entries.push({ key: "up", label: qsTr("Move up"), icon: Icons.arrowUp, hint: Format.withKeys(qsTr("Alt+Up")), enabled: step("up") })
        entries.push({ key: "down", label: qsTr("Move down"), icon: Icons.arrowDown, hint: Format.withKeys(qsTr("Alt+Down")), enabled: step("down") })
        if (!stacked) {
            entries.push({ key: "left", label: qsTr("Move left"), hint: Format.withKeys(qsTr("Alt+Left")), enabled: step("left") })
            entries.push({ key: "right", label: qsTr("Move right"), hint: Format.withKeys(qsTr("Alt+Right")), enabled: step("right") })
            entries.push({ separator: true })
            entries.push({ key: "wider", label: qsTr("Wider"), icon: Icons.wide, hint: Format.withKeys(qsTr("Shift+Right")),
                           enabled: resizeTarget(layout, id, "right") !== null })
            entries.push({ key: "narrower", label: qsTr("Narrower"), hint: Format.withKeys(qsTr("Shift+Left")),
                           enabled: resizeTarget(layout, id, "left") !== null })
        }
        if (s.sizes.length > 1) {
            entries.push({ separator: true })
            for (let i = 0; i < s.sizes.length; i++) {
                const size = s.sizes[i]
                entries.push({ key: "size:" + size, checked: c.size === size,
                               label: qsTr("%1 · %2").arg(sizeName(size)).arg(sizeDetail(id, size)) })
            }
        }
        if (s.autoHide)
            entries.push({ key: "autoHide", label: qsTr("Hide when nothing plays"), checked: c.autoHide === true })
        if (s.items && s.items.length > 0)
            entries.push({ key: "choose", label: qsTr("Choose what it shows…"), icon: Icons.listBullets })
        entries.push({ separator: true })
        if (s.hideable)
            entries.push({ key: "hide", label: qsTr("Hide from Home"), icon: Icons.eyeOff, hint: qsTr("Del") })
        if (!editing)
            entries.push({ key: "customize", label: qsTr("Customize Home…"), icon: Icons.edit, hint: Format.keys("Ctrl+E") })
        return entries
    }
    function runMenu(id, key) {
        if (key === "up" || key === "down" || key === "left" || key === "right")
            moveCard(id, key)
        else if (key === "wider")
            resizeCard(id, "right")
        else if (key === "narrower")
            resizeCard(id, "left")
        else if (key.startsWith("size:"))
            setSize(id, key.slice(5))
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

    // An arrow key's direction, or "".
    function arrow(key) {
        switch (key) {
        case Qt.Key_Up: return "up"
        case Qt.Key_Down: return "down"
        case Qt.Key_Left: return "left"
        case Qt.Key_Right: return "right"
        }
        return ""
    }
    // Whether the card took the key. Outside edit mode only the menu keys.
    function handleKey(id, event, source) {
        const menuKey = event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier))
        if (menuKey) {
            menuRequested(id, source, Math.max(0, source.width - 280), 40, true)
            return true
        }
        if (!editing)
            return false
        const dir = arrow(event.key)
        const shift = (event.modifiers & Qt.ShiftModifier) !== 0
        const others = (event.modifiers & (Qt.ControlModifier | Qt.MetaModifier)) !== 0
        const alt = (event.modifiers & Qt.AltModifier) !== 0
        if (picked === id) {
            if (dir.length > 0 && !others) {
                if (shift)
                    resizePicked(dir)
                else
                    movePicked(dir)
                return true
            }
            switch (event.key) {
            case Qt.Key_Space:
            case Qt.Key_Return:
            case Qt.Key_Enter: dropPicked(); return true
            case Qt.Key_Escape: cancelPick(); return true
            }
            return true
        }
        if (picked.length > 0 || holding || others)
            return false
        if (dir.length > 0) {
            // Shift resizes; arrows alone (or with Alt) move.
            if (shift && !alt)
                resizeCard(id, dir)
            else if (!shift)
                moveCard(id, dir)
            else
                return false
            return true
        }
        if (alt)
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
        case Qt.Key_Delete: hide(id); return true
        }
        return false
    }
}
