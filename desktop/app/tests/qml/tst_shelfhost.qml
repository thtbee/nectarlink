// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import QtTest
import app.nectarlink

// The Shelf's window kept between openings (#1391): the next opening gets the
// same one, as good as new, and it holds no clips while it's hidden.
Item {
    id: root
    width: 400
    height: 300

    readonly property rect noZone: Qt.rect(0, 0, 0, 0)

    function clip(id, text, extra) {
        return Object.assign({
            id: id, kind: "text", text: text, imageDataUrl: "", deviceName: "Pixel",
            incoming: true, timestamp: 1765000000, pinned: false
        }, extra || {})
    }

    function findAll(item, predicate, out) {
        const list = out || []
        if (!item)
            return list
        if (predicate(item))
            list.push(item)
        const kids = item.children || []
        for (let i = 0; i < kids.length; i++)
            findAll(kids[i], predicate, list)
        return list
    }

    function named(window, name) {
        return findAll(window.contentItem, it => it.objectName === name)[0] || null
    }

    // Everything a window's own properties say, for one to be compared with another.
    function state(window) {
        // The clock, and what the system decides.
        const skipped = ["incognitoNow", "active", "visibility", "objectName"]
        const out = {}
        for (const name in window) {
            const value = window[name]
            if (skipped.indexOf(name) >= 0 || typeof value === "function")
                continue
            if (value === null || value === undefined || ["number", "string", "boolean"].indexOf(typeof value) >= 0)
                out[name] = String(value)
            else if (Array.isArray(value))
                out[name] = "list of " + value.length
            else if (value.width !== undefined && value.objectName === undefined)
                out[name] = String(value)
        }
        const search = named(window, "shelfSearch")
        out.search = search.text + (search.activeFocus ? " focused" : "")
        out.undo = String(search.canUndo)
        out.scrolled = String(named(window, "shelfContent").contentY)
        out.open = findAll(window.contentItem, it => it.opened === true).length + " open"
        out.entries = findAll(window.contentItem, it => typeof it.openAt === "function")
            .map(menu => menu.entries.length + (menu.returnFocus ? " focus" : "")).join(", ")
        return out
    }

    // Every text in the window, shown or not.
    function texts(window) {
        return findAll(window.contentItem, it => typeof it.text === "string").map(it => it.text).join("\n")
    }

    // Where focus goes as the Shelf closes.
    Window {
        id: other
        width: 80
        height: 60
        visible: true
    }

    Component {
        id: hostComponent
        ShelfHost { keeps: true }
    }
    SignalSpy {
        id: released
        signalName: "released"
    }

    TestCase {
        name: "ShelfHost"
        when: windowShown

        property var host: null

        function init() {
            ClipboardOverlays.shelfCalls = []
            ClipboardOverlays.shelfNoActivate = false
            ClipboardOverlays.applyClipboardHistoryPolicy(false, 50, 604800)
            Preferences.shelfControls = "{}"
            Preferences.shelfGeometry = "null"
            Appearance.reduceMotion = true
            const clips = [root.clip("p1", "secret pin", { pinned: true }), root.clip("p2", "secret pin 2", { pinned: true })]
            for (let i = 0; i < 40; i++)
                clips.push(root.clip("r" + i, "secret note " + i + "\nsecond line"))
            ClipboardHistory.setClips(clips)
            host = hostComponent.createObject(root)
            released.target = host
            released.clear()
        }

        function cleanup() {
            released.target = null
            const window = host.window || host.kept
            if (window)
                window.destroy()
            host.destroy()
            host = null
            ClipboardOverlays.shelfNoActivate = false
            wait(0)
        }

        function openShelf(zone, onLeft) {
            host.open(zone || root.noZone, Boolean(onLeft))
            verify(host.window)
            tryVerify(() => host.window.visible && host.window.drawn)
            return host.window
        }

        function openToUse() {
            const window = openShelf()
            tryVerify(() => window.wasActive)
            tryVerify(() => window.trackingGeometry && !window.placing)
            verify(!window.keepOpen && !window.closing)
            // So that focus moving about in the tests doesn't close it.
            window.keepOpen = true
            return window
        }

        function closeShelf() {
            host.close()
            compare(host.window, null)
            tryVerify(() => !host.leaving)
            other.requestActivate()
            tryVerify(() => other.active)
        }

        function test_the_next_opening_gets_the_same_window() {
            const window = openToUse()
            closeShelf()
            compare(host.kept, window)
            verify(!window.visible)
            compare(ClipboardOverlays.shelfCalls.filter(call => call.name === "dropSurface").length, 1)
            compare(openToUse(), window)
            compare(host.kept, null)
            compare(ClipboardOverlays.shelfCalls.filter(call => call.name === "drawn").length, 2)
        }

        function test_an_opening_after_heavy_use_is_as_a_new_one() {
            const window = openToUse()
            const fresh = root.state(window)
            verify(Object.keys(fresh).length > 60, "the window's own state is read")

            // Its sheets and menus, first: each takes the focus as it opens.
            for (const it of root.findAll(window.contentItem, i => typeof i.openAt === "function"))
                it.openAt(window.contentItem, 5, 5, [{ key: "a", label: "secret entry" }], true)
            for (const it of root.findAll(window.contentItem, i => i.dismissable !== undefined && typeof i.open === "function"))
                it.open()
            for (const it of root.findAll(window.contentItem, i => i.removePinned !== undefined))
                it.removePinned = true
            window.keepOpen = true
            window.selectedClip = window.recentClips[0]
            window.lastTap = { key: "r0" }
            window.setOpenClip("r0", null)
            root.named(window, "shelfSearch").text = "secret"
            window.filter = "text"
            root.named(window, "shelfContent").contentY = 300
            window.queueSendToPhone([], "secret text", "", "", [])
            window.heldAway = true
            window.droppedWhileHeld = true
            window.keptByDrop = true
            window.focusRefused = true
            closeShelf()

            compare(openToUse(), window)
            const again = root.state(window)
            for (const name in fresh)
                compare(again[name], fresh[name], name)
        }

        function test_a_hidden_window_holds_no_clips() {
            const window = openToUse()
            verify(root.texts(window).includes("secret note 0"))
            const edits = root.findAll(window.contentItem, it => it.editText !== undefined)
            compare(edits.length, 1)
            edits[0].editText.text = "secret edit"
            window.selectedClip = window.recentClips[0]
            closeShelf()

            compare(window.history.length, 0)
            compare(window.selectedClip, null)
            tryVerify(() => !root.texts(window).includes("secret"))
            // A clip copied meanwhile doesn't get in either.
            ClipboardHistory.setClips([root.clip("n1", "secret new one")])
            compare(window.history.length, 0)
            verify(!root.texts(window).includes("secret"))

            openToUse()
            compare(window.history.length, 1)
            verify(root.texts(window).includes("secret new one"))
        }

        function test_the_edit_box_starts_at_its_top() {
            const window = openToUse()
            const sheet = root.findAll(window.contentItem, it => it.editText !== undefined)[0]
            const box = root.named(window, "shelfEditFlick")
            const long = Array(40).fill("line").join("\n")
            const edit = (text) => {
                sheet.editText.text = text
                sheet.open()
                sheet.editText.forceActiveFocus()
            }
            edit(long)
            compare(box.contentY, 0)
            tryVerify(() => box.contentHeight > box.height + 150)
            // Scrolled with the wheel, so the caret stays at the top.
            box.contentY = 150
            sheet.close()
            edit("short")
            compare(box.contentY, 0, "another clip")
            sheet.close()
            // The same clip again, left at its end.
            edit(long)
            sheet.editText.cursorPosition = long.length
            tryVerify(() => box.contentY > 0)
            sheet.close()
            edit(long)
            compare(box.contentY, 0, "the same clip")
            compare(sheet.editText.cursorPosition, 0)
            box.contentY = 150
            closeShelf()
            compare(openToUse(), window)
            edit("short")
            compare(box.contentY, 0, "after the Shelf was closed")
        }

        function test_no_sheet_fades_on_a_hidden_window() {
            const window = openToUse()
            const sheets = root.findAll(window.contentItem, it => typeof it.closeNow === "function")
            compare(sheets.length, 2)
            for (const sheet of sheets)
                sheet.open()
            window.keepOpen = true
            tryVerify(() => sheets.every(sheet => sheet.entrance === 1))
            window.putAway()
            for (const sheet of sheets) {
                verify(!sheet.opened)
                verify(!sheet.visible)
                compare(sheet.entrance, 0)
            }
        }

        function test_history_cleared_while_hidden_opens_empty() {
            const window = openToUse()
            closeShelf()
            ClipboardHistory.setClips([])
            openToUse()
            verify(window.historyEmpty)
            verify(!root.texts(window).includes("secret"))
        }

        function test_from_the_edge_then_by_shortcut() {
            const window = openShelf(Qt.rect(0, 340, 4, 400), true)
            verify(window.edgeOpened)
            compare(window.x, 0)
            closeShelf()

            openToUse()
            verify(!window.edgeOpened)
            verify(!window.edgeOnLeft)
            compare(window.x, 1920 - window.firstWidth - 12, "at its own place, not the edge's")
            closeShelf()

            openShelf(Qt.rect(1916, 340, 4, 400), false)
            verify(window.edgeOpened)
            compare(window.x, 1920 - window.width)
        }

        function test_over_a_full_screen_app_after_it_had_focus() {
            const window = openToUse()
            const search = root.named(window, "shelfSearch")
            verify(search.activeFocus)
            closeShelf()
            // Checked here: the off-screen platform gives even this window focus as it shows.
            verify(!search.activeFocus && !search.focus)
            ClipboardOverlays.shelfNoActivate = true
            openShelf()
            verify(window.noActivate)
            verify(window.flags & Qt.WindowDoesNotAcceptFocus)
        }

        function test_a_place_moved_to_is_remembered() {
            const window = openToUse()
            window.x = 100
            window.y = 120
            tryVerify(() => window.geometryDirty && window.x === 100 && window.y === 120)
            closeShelf()
            compare(JSON.parse(Preferences.shelfGeometry).slice(0, 2), [100, 120])
        }

        function test_opened_again_before_it_was_put_away() {
            const window = openToUse()
            window.filter = "links"
            host.close()
            openShelf()
            compare(host.window, window)
            compare(window.filter, "all")
            wait(0)
            verify(window.visible, "putting it away doesn't come after it opened")
        }

        function test_it_is_let_go_after_a_while() {
            openToUse()
            host.keepMs = 50
            closeShelf()
            verify(host.kept)
            tryVerify(() => host.kept === null)
            compare(released.count, 1)
            openToUse()
        }

        function test_an_open_one_is_not_let_go() {
            openToUse()
            host.keepMs = 50
            closeShelf()
            openToUse()
            wait(100)
            verify(host.window && host.window.visible)
            compare(released.count, 0)
        }

        function test_it_goes_as_it_closes_where_it_is_not_kept() {
            host.keeps = false
            openToUse()
            closeShelf()
            compare(host.kept, null)
        }

        // What was drawn of the clips goes with the native window, so there
        // must be none left in it by then.
        function test_it_is_empty_when_its_drawing_is_dropped() {
            const window = openToUse()
            let clips = -1
            const seen = () => {
                const calls = ClipboardOverlays.shelfCalls
                if (calls.length > 0 && calls[calls.length - 1].name === "dropSurface")
                    clips = window.history.length + root.findAll(window.contentItem,
                        it => String(it.objectName).startsWith("shelfClipPreview_")).length
            }
            ClipboardOverlays.shelfCallsChanged.connect(seen)
            closeShelf()
            ClipboardOverlays.shelfCallsChanged.disconnect(seen)
            compare(clips, 0)
            verify(!window.visible)
        }

        function test_one_that_never_drew_is_not_kept() {
            host.open(root.noZone, false)
            verify(!host.window.drawn)
            closeShelf()
            compare(host.kept, null)
        }

        function test_one_closed_during_a_drag_is_not_used_again() {
            const window = openToUse()
            window.nativeDragActive = true
            closeShelf()
            compare(host.kept, null)
        }
    }
}
