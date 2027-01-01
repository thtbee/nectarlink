// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink
import "../../qml/pages" as Pages

// How Calls, Apps, Deck and Files move: rows that stay glide to their place,
// another search or page is just there or comes from its side, a drag ends
// where it was let go, and nothing runs on after it.
Item {
    id: root
    width: 1100
    height: 800

    Component { id: callsPage; Pages.CallsPage { anchors.fill: parent; active: true; deviceId: "phone"; deviceName: "Pixel" } }
    Component { id: appsPage; Pages.AppsPage { anchors.fill: parent; active: true; deviceId: "dev-1"; deviceName: "Pixel" } }
    Component { id: deckPage; Pages.DeckPage { anchors.fill: parent; active: true } }
    Component { id: filesPane; PhoneFilesPane { anchors.fill: parent; active: true; deviceId: "phone"; deviceName: "Pixel" } }

    TestCase {
        name: "MediaMotion"
        when: windowShown

        function init() { Appearance.reduceMotion = false }
        function cleanup() { Appearance.reduceMotion = true }

        function drawn(item) { return item.mapToItem(root, 0, 0) }
        function make(component) {
            const page = createTemporaryObject(component, root)
            verify(page)
            waitForPolish(page)
            // Past what has only just been made.
            wait(150)
            return page
        }
        function gliding(item) {
            for (const child of item.children)
                if (child.moving === true)
                    return true
            return false
        }

        // ---- Calls ----
        function call(n) { return { id: "c" + n, name: "Person " + n, number: "555" + n, direction: "incoming", date: 1700000000000 - n * 1000, duration: 5 } }
        function calls(from, to) {
            const out = []
            for (let i = from; i < to; i++)
                out.push(call(i))
            return JSON.stringify(out)
        }

        function test_a_new_call_moves_the_others_down() {
            PhoneCall.callLog = calls(5, 15)
            const page = make(callsPage)
            const list = findChild(page, "recentList")
            const second = list.itemAtIndex(1)
            const before = drawn(second).y
            PhoneCall.callLog = calls(4, 15)
            waitForPolish(list)
            compare(list.itemAtIndex(2), second, "the row is kept")
            verify(second.y > before - drawn(list).y + 30, "its place is the new one at once")
            verify(Math.abs(drawn(second).y - before) < 40, "it's drawn on its way there")
            tryVerify(() => !gliding(second), 2000)
            fuzzyCompare(drawn(second).y, drawn(list).y + second.y - list.contentY, 0.01)
            verify(!second.layer.enabled)
        }

        // One goes as another comes, and the day's heading moves on to that:
        // Qt breaks the leaving off, and nothing of the row may stay behind.
        function test_a_call_that_goes_as_another_comes_leaves_nothing_behind() {
            PhoneCall.callLog = calls(5, 11)
            const page = make(callsPage)
            const list = findChild(page, "recentList")
            PhoneCall.callLog = JSON.stringify([4, 5, 6, 8, 9, 10].map(call))
            wait(800)
            compare(list.count, 6)
            let rows = 0
            for (const child of list.contentItem.children) {
                if (child.entry === undefined || !child.visible)
                    continue
                rows++
                verify(child.index >= 0, child.entry.id + " is still on the screen")
            }
            compare(rows, 6)
        }

        function test_a_search_puts_the_rows_there_at_once() {
            PhoneCall.contacts = JSON.stringify([1, 2, 3, 4, 5, 6].map(n => ({ id: "p" + n, name: (n % 2 ? "Odd " : "Even ") + n, starred: false, numbers: [{ number: "555" + n }] })))
            const page = make(callsPage)
            page.tab = "contacts"
            wait(500)
            const list = findChild(page, "contactList")
            compare(list.count, 6)
            let search = null
            const look = item => {
                if (item.hint === "Search contacts" && item.text !== undefined)
                    search = item
                for (const child of item.children)
                    look(child)
            }
            look(page)
            verify(search)
            search.text = "Even"
            compare(list.count, 3)
            waitForPolish(list)
            compare(list.itemAtIndex(0).contact.id, "p2")
            verify(!gliding(list.itemAtIndex(0)), "nothing glides at each letter")
            search.text = ""
            compare(list.count, 6)
        }

        // Scrolled down, another search starts with its first row. The same one read again
        // leaves the list where it is.
        function test_another_search_starts_at_the_top_data() {
            return [{ tag: "contacts", list: "contactList" }, { tag: "recent", list: "recentList" }]
        }
        function test_another_search_starts_at_the_top(data) {
            const people = n => ({ id: "p" + n, name: "Person " + n, starred: false, numbers: [{ number: "555" + n }] })
            const some = (from) => {
                const out = []
                for (let i = from; i < 300; i++)
                    out.push(data.tag === "contacts" ? people(i) : call(i))
                return JSON.stringify(out)
            }
            const give = json => {
                if (data.tag === "contacts")
                    PhoneCall.contacts = json
                else
                    PhoneCall.callLog = json
            }
            const before = data.tag === "contacts" ? PhoneCall.contacts : PhoneCall.callLog
            give(some(1))
            const page = make(callsPage)
            page.tab = data.tag
            wait(500)
            const list = findChild(page, data.list)
            const search = findChild(page, "callsSearch")
            const first = () => {
                waitForPolish(list)
                const row = list.itemAtIndex(0)
                return row !== null && Math.abs(drawn(row).y - drawn(list).y) < 1
            }
            verify(first())
            list.positionViewAtIndex(150, ListView.Beginning)
            verify(!first())
            search.text = "1"
            verify(list.count > 100 && list.count < 299)
            verify(first(), "the first match is in view")
            list.positionViewAtIndex(60, ListView.Beginning)
            waitForPolish(list)
            const at = list.itemAtIndex(60), y = drawn(at).y
            give(some(2))
            waitForPolish(list)
            tryVerify(() => !gliding(at), 2000)
            fuzzyCompare(drawn(at).y, y, 1, "the same search read again stays where it is")
            search.text = ""
            compare(list.count, 298)
            verify(first(), "and all of them start at the first")
            give(before)
        }

        function test_the_tabs_come_from_their_sides_and_stop() {
            const page = make(callsPage)
            const turn = findChild(page, "contactsTurn")
            page.tab = "contacts"
            verify(turn.moving)
            page.tab = "recent"
            page.tab = "contacts"
            tryVerify(() => !turn.moving && !findChild(page, "recentTurn").moving, 2000)
            compare(turn.parent.opacity, 1)
        }

        function test_a_contact_makes_room_above_the_keys() {
            const page = make(callsPage)
            const column = findChild(page, "callsColumn")
            const dialer = column.children[column.children.length - 2]
            const before = drawn(dialer).y
            page.selectedContact = { id: "p1", name: "Ana", numbers: [{ number: "5551" }] }
            waitForPolish(column)
            verify(Math.abs(drawn(dialer).y - before) < 40, "from where it was, not a jump")
            wait(1000)
            verify(drawn(dialer).y > before + 40, "to its new place")
        }

        // ---- Apps ----
        function app(n) { return { key: "app" + n, pkg: "app" + n, label: "App " + n, icon: "" } }
        function test_a_pinned_app_let_go_glides_to_its_place() {
            Mirror.reset()
            Preferences.pins = ({ "dev-1": ["app0", "app1", "app2"] })
            const states = {}
            states["dev-1:mirroring.app_windows"] = { state: "available" }
            AppController.featureStates = states
            AppController.capsRevision++
            Mirror.apps = JSON.stringify([0, 1, 2, 3, 4, 5].map(app))
            Mirror.appsDevice = "dev-1"
            Mirror.appsState = "ready"
            const page = make(appsPage)
            const row = findChild(page, "pinnedApps")
            const first = findChild(page, "pinnedApp_0")
            const w = first.width, y = first.height / 2
            mousePress(row, w / 2, y)
            mouseMove(row, w / 2 + 20, y, -1, Qt.LeftButton)
            tryCompare(row, "dragFrom", 0)
            mouseMove(row, w * 2.4, y + 10, -1, Qt.LeftButton)
            const held = drawn(first).x
            fuzzyCompare(held, drawn(row).x + w * 1.9, 1, "it's under the pointer, not behind it")
            wait(300)
            mouseRelease(row, w * 2.4, y + 10)
            verify(Math.abs(drawn(first).x - held) < 30, "it goes on from where it was let go")
            tryVerify(() => first.app.key === "app0" && first.x === w * 2, 1000, "the same item, in its new place")
            tryVerify(() => !gliding(first), 2000)
            fuzzyCompare(drawn(first).x, drawn(row).x + w * 2, 0.01)
        }

        // ---- Deck ----
        function deck(a, b) {
            const tile = id => ({ id: id, kind: "shortcut", label: id, icon: "keyboard", color: "amber", param: "", subtitle: "" })
            return JSON.stringify([{ id: "one", name: "One", tiles: a.map(tile) }, { id: "two", name: "Two", tiles: b.map(tile) }])
        }
        function test_deck_tiles_keep_their_items_and_pages_turn() {
            DeckController.pagesJson = deck(["a", "b", "c"], ["x"])
            const page = make(deckPage)
            const c = findChild(page, "deckTile_c")
            const before = drawn(c)
            DeckController.pagesJson = deck(["c", "a", "b"], ["x"])
            waitForPolish(c.parent)
            compare(findChild(page, "deckTile_c"), c, "the tile is kept")
            verify(Math.abs(drawn(c).x - before.x) < 80, "drawn on its way")
            compare(c.x, 0)
            const turn = findChild(page, "deckTurn"), glides = findChild(page, "deckGlides")
            tryVerify(() => !glides.glideOf(c).moving, 2000)
            const mark = findChild(page, "deckTabMarker")
            const from = mark.x
            page.currentPageIndex = 1
            verify(turn.moving)
            const x = findChild(page, "deckTile_x")
            verify(!glides.glideOf(x).moving, "the page turns as one")
            tryVerify(() => !turn.moving && !mark.moving, 2000)
            verify(mark.x > from + 20)
            DeckController.pagesJson = "[]"
        }

        // ---- Files ----
        function test_files_close_the_gap_and_folders_turn() {
            PhoneFiles.reset()
            DeviceList.clear()
            DeviceList.append({ deviceId: "phone", name: "Pixel", kind: "phone", online: true })
            DeviceList.revision++
            AppController.featureStates = { "files.browse_phone": { state: "available" } }
            AppController.capsRevision++
            const row = name => PhoneFiles.row(name, false, false)
            PhoneFiles.folder = "Download"
            PhoneFiles.fill("Download", ["a", "b", "c", "d"].map(row))
            const pane = make(filesPane)
            wait(500)
            const list = findChild(pane, "filesList"), turn = findChild(pane, "filesTurn")
            const d = list.itemAtIndex(3)
            const before = drawn(d).y
            PhoneFiles.fill("Download", ["a", "c", "d"].map(row))
            waitForPolish(list)
            compare(list.itemAtIndex(2), d, "the row is kept")
            verify(Math.abs(drawn(d).y - before) < 30)
            tryVerify(() => !gliding(d), 2000)
            verify(!turn.moving, "the same folder doesn't turn")
            PhoneFiles.folder = "Download/In"
            PhoneFiles.fill("Download/In", ["e", "f"].map(row))
            verify(turn.moving, "another one does")
            compare(list.count, 2)
            tryVerify(() => !turn.moving, 2000)
            compare(list.opacity, 1)
        }

        function test_with_reduced_motion_everything_is_there() {
            Appearance.reduceMotion = true
            DeckController.pagesJson = deck(["a", "b", "c"], ["x"])
            const page = make(deckPage)
            const c = findChild(page, "deckTile_c")
            DeckController.pagesJson = deck(["c", "a", "b"], ["x"])
            waitForPolish(c.parent)
            compare(c.x, 0)
            fuzzyCompare(drawn(c).x, drawn(c.parent).x, 0.01)
            DeckController.pagesJson = "[]"
        }
    }
}
