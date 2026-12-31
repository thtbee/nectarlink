// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Editing the Deck: what's typed in a step is what Save sends, tabs that
// don't fit scroll instead of running under the page's menu, and a page or
// tile with something in it isn't deleted by one click.
Item {
    id: root
    width: 740
    height: 800

    DeckPage { id: deck; width: root.width; height: root.height; active: true }

    TestCase {
        name: "DeckEditing"
        when: windowShown

        function find(item, matches) {
            if (!item) return null
            if (matches(item)) return item
            for (const child of item.children || []) {
                const hit = find(child, matches)
                if (hit) return hit
            }
            return null
        }
        function field(name) {
            return find(deck, (i) => i.cursorPosition !== undefined && i.Accessible.name === name)
        }

        function init() {
            DeckController.removed = []
            DeckController.savedTile = null
            const tiles = [{ id: "t1", label: "One", kind: "volume_up", icon: "", color: "amber" }]
            DeckController.pagesJson = JSON.stringify([
                { id: "main", name: "Main", tiles: tiles }, { id: "empty", name: "Empty", tiles: [] }
            ])
            deck.currentPageIndex = 0
        }

        function editor() { return find(deck, (i) => i.typeStep !== undefined) }

        function test_save_sends_what_was_typed_in_a_step() {
            const sheet = editor()
            sheet.actionKind = "macro"
            sheet.setSteps([])
            sheet.open()
            sheet.addStep("open_url")
            let box = null
            tryVerify(() => (box = field(qsTranslate("DeckPage", "Step %1 value").arg(1))) !== null)
            box.forceActiveFocus()
            keyClick(Qt.Key_End)
            for (const letter of "abc")
                keyClick(letter)
            verify(box.activeFocus, "the box stays while it's typed in")
            compare(JSON.parse(sheet.paramValue)[0].param, "https://abc")
            sheet.addStep("open_url")
            compare(sheet.macroSteps.map((s) => s.param), ["https://abc", "https://"])
            sheet.close()
        }

        function test_that_a_path_stays_here_is_said_only_under_a_path_or_command() {
            const sheet = editor()
            sheet.open()
            const note = findChild(sheet, "deckStaysHereNote")
            verify(note !== null)
            for (const kind of ["launch_app", "run_command"]) {
                sheet.actionKind = kind
                tryCompare(note, "visible", true, 1000, kind)
            }
            for (const kind of ["shortcut", "open_url", "type_text", "volume_up"]) {
                sheet.actionKind = kind
                tryCompare(note, "visible", false, 1000, kind)
            }
            sheet.close()
        }

        // A tile that opens a group of phone apps (#1085) is named after it.
        function test_a_tile_can_open_an_app_group() {
            const sheet = editor()
            Preferences.groups = []
            Preferences.pinsRevision++
            deck.openAddTile()
            sheet.selectKind("app_group")
            const none = findChild(findChild(sheet, "deckGroupPicker"), "deckNoGroups")
            tryCompare(none, "visible", true)
            Preferences.groups = [{ id: "g1", device: "dev-1", name: "Updates", apps: ["com.a"] }]
            Preferences.pinsRevision++
            tryCompare(none, "visible", false)
            const chip = findChild(findChild(sheet, "deckGroupPicker"), "deckAppGroup_g1")
            verify(chip && chip.visible)
            chip.clicked()
            compare(sheet.paramValue, "g1")
            compare(sheet.tileLabel, "Updates")
            verify(chip.selected)
            sheet.selectKind("macro")
            sheet.addStep("app_group")
            compare(sheet.macroSteps[0].kind, "app_group")
            sheet.close()
            Preferences.groups = []
            Preferences.pinsRevision++
        }

        function test_a_wait_is_kept_as_it_is_typed_and_held_to_ten_seconds() {
            const sheet = editor()
            sheet.actionKind = "macro"
            sheet.setSteps([])
            sheet.open()
            sheet.addStep("volume_up")
            sheet.addStep("volume_down")
            let box = null
            tryVerify(() => (box = field(qsTranslate("DeckPage", "Seconds to wait after step %1").arg(1))) !== null)
            box.forceActiveFocus()
            box.selectAll()
            keyClick("9")
            compare(sheet.macroSteps[0].delay, 9000)
            keyClick("9")
            compare(sheet.macroSteps[0].delay, 10000)
            keyClick(Qt.Key_Return)
            compare(box.text, "10")
            sheet.close()
        }

        function test_a_tile_asks_before_it_goes() {
            deck.openEditTile(deck.currentTiles[0])
            const button = findChild(editor(), "deckDelete")
            button.clicked()
            compare(DeckController.removed, [])
            verify(button.arming, "a double click isn't an answer")
            compare(button.variant, "danger")
            button.clicked()
            compare(DeckController.removed, ["main/t1"])
            deck.openEditTile(deck.currentTiles[0])
            compare(button.variant, "text", "asks anew each time")
            editor().close()
        }

        function test_a_page_with_tiles_asks_before_it_goes() {
            const tabs = find(deck, (i) => i.openMenu !== undefined && i.newPage !== undefined)
            tabs.run("delete")
            const sheet = findChild(deck, "deckDeletePage")
            verify(sheet.opened)
            compare(DeckController.removed, [])
            findChild(sheet, "confirmAction").clicked()
            compare(DeckController.removed, ["main"])
            deck.currentPageIndex = 1
            tabs.run("delete")
            compare(DeckController.removed, ["main", "empty"], "an empty one goes at once")
        }

        function test_tabs_never_reach_the_page_menu() {
            const pages = []
            for (let i = 0; i < 8; i++)
                pages.push({ id: "p" + i, name: i === 3 ? "A page with a very long name, longer than a tab" : "Page number " + i, tiles: [] })
            DeckController.pagesJson = JSON.stringify(pages)
            const strip = findChild(deck, "deckTabs")
            const menu = findChild(deck, "deckPageMenu")
            tryVerify(() => strip.contentWidth > strip.width)
            verify(strip.x + strip.width <= menu.x)
            deck.currentPageIndex = 7
            const tab = find(strip, (i) => i.index === 7 && i.text !== undefined)
            tryVerify(() => {
                const x = tab.mapToItem(strip, 0, 0).x
                return x >= 0 && x + tab.width <= strip.width
            }, 2000, "the open page's tab is in view")
            const long = find(strip, (i) => i.index === 3 && i.text !== undefined)
            verify(long.width <= 160)
        }
    }
}
