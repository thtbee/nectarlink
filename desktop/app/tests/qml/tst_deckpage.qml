// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink
import "../../qml/pages" as Pages

// The Deck page: a click runs a tile, the pencil and the menu edit it, tiles
// nobody renamed are called what the app's language calls them, and the
// editor's key field takes the keys you press.
Item {
    id: root
    width: 1100
    height: 800

    Pages.DeckPage { id: page; anchors.fill: parent; active: true }

    TestCase {
        name: "DeckPage"
        when: windowShown

        function init() {
            DeckController.pagesJson = JSON.stringify([{ id: "main", name: "Main", tiles: [
                { id: "t1", kind: "media_play_pause", label: "Play / pause", icon: "play", color: "amber", param: "", subtitle: "" },
                { id: "t2", kind: "shortcut", label: "New tab", icon: "keyboard", color: "amber", param: "t", ctrl: true, subtitle: "" },
                { id: "t3", kind: "restart_pc", label: "Reboot", icon: "restart", color: "amber", param: "", subtitle: "" },
                { id: "t4", kind: "touchpad", label: "Touchpad", icon: "touchpad", color: "blue", param: "", subtitle: "" }
            ] }])
            page.onMac = false
            DeckController.calls = []
        }
        function cleanup() {
            editor().close()
            // Its card takes the clicks until it has faded out.
            tryVerify(() => !editor().visible)
            DeckController.pagesJson = "[]"
        }
        function tile(id) {
            const found = findChild(page, "deckTile_" + id)
            verify(found, id)
            return found
        }
        function editor() {
            // The editor is the sheet with the list of actions.
            let item = findChild(page, "deckKinds")
            while (item && item.actionKind === undefined)
                item = item.parent
            verify(item)
            return item
        }

        function test_screenOffChoices() {
            for (const supported of [true, false]) {
                DeckController.screenOffSupported = supported
                for (const choices of [page.availableChoices, page.stepChoices]) {
                    compare(choices.some(c => c.id === "screen_off"), supported)
                    verify(choices.some(c => c.id === "lock_pc"))
                }
            }
        }

        function test_every_action_is_in_one_group() {
            const grouped = page.actionGroups.reduce((all, g) => all.concat(g.choices.map(c => c.id)), [])
            compare(grouped.slice().sort(), page.availableChoices.map(c => c.id).sort())
            compare(page.actionGroups[page.actionGroups.length - 1].choices.map(c => c.id), ["restart_pc", "shut_down_pc"],
                    "Restart and Shut down stand apart")
        }

        function test_a_click_runs_a_tile_and_the_pencil_edits_it() {
            waitForRendering(page, 500)
            mouseClick(tile("t1"), 40, 90)
            compare(DeckController.calls, [["test", "t1"]])
            const sheet = editor()
            verify(!sheet.opened)
            mouseClick(findChild(tile("t2"), "deckEdit"))
            compare(DeckController.calls.length, 1, "the pencil runs nothing")
            verify(sheet.opened)
            compare(sheet.tileId, "t2")
            sheet.close()
        }

        function test_restart_never_runs_from_here() {
            waitForRendering(page, 500)
            mouseClick(tile("t3"), 40, 90)
            compare(DeckController.calls, [])
            const sheet = editor()
            verify(sheet.opened)
            compare(sheet.tileId, "t3")
            sheet.close()
        }

        // The touchpad opens on the phone (#1704): here it's only edited.
        function test_the_touchpad_tile_is_edited_here_and_opens_on_the_phone() {
            waitForRendering(page, 500)
            const pad = tile("t4")
            compare(page.iconPathFor("touchpad", "touchpad"), Icons.touchpad)
            verify(page.iconChoices.includes("touchpad"))
            verify(!pad.runs)
            mouseClick(pad, 40, 90)
            compare(DeckController.calls, [], "nothing runs on the PC")
            const sheet = editor()
            verify(sheet.opened)
            compare(sheet.tileId, "t4")
            const note = findChild(sheet, "deckTouchpadNote")
            tryVerify(() => note.visible)
            sheet.selectKind("volume_up")
            verify(!note.visible)
            sheet.close()
            verify(page.availableChoices.some(c => c.id === "touchpad"))
            verify(!page.stepChoices.some(c => c.id === "touchpad"), "not a step of a macro")
            page.onMac = true
            verify(!page.availableChoices.some(c => c.id === "touchpad"), "a Mac takes no input from a phone")
        }

        function test_the_keyboard_runs_edits_and_opens_the_menu() {
            tile("t1").forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Space)
            compare(DeckController.calls, [["test", "t1"]])
            keyClick(Qt.Key_F2)
            const sheet = editor()
            verify(sheet.opened)
            sheet.close()
            tile("t1").forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_F10, Qt.ShiftModifier)
            const menu = findChild(page, "deckTileMenu")
            verify(menu.opened)
            compare(menu.entries.filter(e => !e.separator).map(e => e.key), ["run", "edit", "earlier", "later"])
            menu.close()
            menu.chosen("later")
            compare(DeckController.calls[1], ["move", 0, 1])
        }

        function test_a_name_nobody_chose_is_saved_plain_and_one_they_chose_stays() {
            compare(page.shownName("media_play_pause", "Play / pause"), page.defaultName("media_play_pause"))
            compare(page.shownName("media_play_pause", "Kitchen"), "Kitchen")
            compare(page.savedName("media_play_pause", page.defaultName("media_play_pause")), "Play / pause")
            compare(page.savedName("media_play_pause", "Kitchen"), "Kitchen")
        }

        function test_deleting_a_tile_takes_two_presses() {
            page.openEditTile(page.currentTiles[1])
            const sheet = editor()
            const button = findChild(sheet, "deckDelete")
            button.clicked()
            compare(DeckController.calls, [])
            compare(button.variant, "danger")
            button.clicked()
            compare(DeckController.calls, [["remove", "t2"]])
            verify(!sheet.opened)
        }

        function test_the_shortcut_takes_the_keys_you_press() {
            page.openEditTile(page.currentTiles[1])
            const sheet = editor()
            const field = findChild(sheet, "deckKeyField")
            tryVerify(() => field.visible)
            compare(field.shownKeys, "Ctrl + T")
            field.listen()
            verify(field.listening)
            keyClick(Qt.Key_F5, Qt.ShiftModifier)
            verify(!field.listening)
            compare([sheet.paramValue, sheet.modCtrl, sheet.modShift], ["f5", false, true])
            compare(field.shownKeys, "Shift + F5")
            field.listen()
            keyClick(Qt.Key_Escape)
            verify(!field.listening)
            compare(sheet.paramValue, "f5", "Escape keeps the keys")
            verify(sheet.opened, "and the editor open")
            sheet.close()
        }
    }
}
