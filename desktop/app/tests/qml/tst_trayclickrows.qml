// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Settings › General › tray clicks (#914): left-click, double-click,
// middle-click and middle double-click each pick what they do from a sheet,
// and the tray menu is only offered where a click can open it. The media
// tray icon's clicks (#1100) are the same rows on their own settings.
Item {
    id: root
    width: 720
    height: 1000

    TrayClickRows {
        id: rows
        width: parent.width
        picker: sheet
    }

    TrayClickRows {
        id: mediaRows
        y: rows.height
        width: parent.width
        picker: sheet
        media: true
    }

    TrayActionSheet { id: sheet }

    TestCase {
        name: "TrayClickRows"
        when: windowShown

        function init() {
            rows.menuOffered = true
            mediaRows.menuOffered = true
            Preferences.trayLeftClick = "open"
            Preferences.trayDoubleClick = "open"
            Preferences.trayMiddleClick = "none"
            Preferences.trayMiddleDoubleClick = "none"
            Preferences.mediaTrayLeftClick = "play_pause"
            Preferences.mediaTrayDoubleClick = "play_pause"
            Preferences.mediaTrayMiddleClick = "next"
            Preferences.mediaTrayMiddleDoubleClick = "previous"
            Preferences.hideTrayIcon = false
            Preferences.skipSeconds = 10
        }

        function cleanup() {
            sheet.close()
            tryCompare(sheet, "visible", false)
        }

        // The button on a click's row, named after the row.
        function buttonIn(row) {
            let found = null
            const find = (node) => {
                for (let i = 0; i < node.children.length && !found; i++) {
                    const c = node.children[i]
                    if (c.Accessible.role === Accessible.Button && c.Accessible.name === row.title)
                        found = c
                    else
                        find(c)
                }
            }
            find(row)
            return found
        }

        function values() {
            return rows.actions.map((a) => a.value)
        }

        // Picks an option the way a keyboard user does: focus it, press Space.
        // (Synthetic mouse clicks don't reach items inside a Sheet's Flickable
        // in this offscreen test window.)
        function choose(value) {
            const option = sheet.optionFor(value)
            verify(option !== null, value + " is offered")
            option.forceActiveFocus()
            keyClick(Qt.Key_Space)
        }

        function openFor(row) {
            const button = buttonIn(row)
            verify(button !== null, row.title)
            mouseClick(button)
            tryCompare(sheet, "opened", true)
            compare(sheet.title, row.title)
        }

        function test_every_action_is_offered_on_every_click() {
            compare(values(), [
                "open", "toggle_window", "command_palette", "menu",
                "page:messages", "page:calls", "page:notifications", "page:photos", "page:apps", "page:deck",
                "flyout", "play_pause", "previous", "next", "skip_back", "skip_forward",
                "player_app", "shelf", "send_files", "mirror", "none"
            ])
            for (const row of [rows.leftClickRow, rows.doubleClickRow, rows.middleClickRow, rows.middleDoubleClickRow]) {
                openFor(row)
                compare(sheet.actions.length, rows.actions.length)
                verify(sheet.optionFor("page:messages") !== null, row.title)
                verify(sheet.optionFor("none") !== null, row.title)
                sheet.close()
                tryCompare(sheet, "visible", false)
            }
        }

        function test_the_four_rows_say_which_click() {
            compare(rows.leftClickRow.title, "Tray left-click")
            compare(rows.doubleClickRow.title, "Tray double-click")
            compare(rows.middleClickRow.title, "Tray middle-click")
            compare(rows.middleDoubleClickRow.title, "Tray middle double-click")
        }

        function test_each_row_shows_what_its_click_does() {
            Preferences.trayDoubleClick = "toggle_window"
            Preferences.trayMiddleDoubleClick = "page:photos"
            compare(buttonIn(rows.leftClickRow).text, "Open NectarLink")
            compare(buttonIn(rows.doubleClickRow).text, "Show or hide window")
            compare(buttonIn(rows.middleClickRow).text, "Nothing")
            compare(buttonIn(rows.middleDoubleClickRow).text, "Open Photos")
            compare(buttonIn(rows.middleDoubleClickRow).Accessible.description, "Open Photos")
            compare(rows.labelFor("bogus"), "Nothing")
        }

        function test_choosing_saves_each_click_on_its_own() {
            rows.choose("left", "flyout")
            rows.choose("double", "send_files")
            rows.choose("middle", "play_pause")
            rows.choose("middle_double", "command_palette")
            compare(Preferences.trayLeftClick, "flyout")
            compare(Preferences.trayDoubleClick, "send_files")
            compare(Preferences.trayMiddleClick, "play_pause")
            compare(Preferences.trayMiddleDoubleClick, "command_palette")
        }

        function test_the_sheet_checks_what_the_click_does_now() {
            Preferences.trayMiddleClick = "play_pause"
            openFor(rows.middleClickRow)
            compare(sheet.current, "play_pause")
            const picked = sheet.optionFor("play_pause")
            compare(picked.Accessible.role, Accessible.RadioButton)
            verify(picked.Accessible.checked)
            verify(!sheet.optionFor("open").Accessible.checked)
        }

        function test_a_pick_in_the_sheet_is_for_that_row_only() {
            openFor(rows.doubleClickRow)
            choose("mirror")
            compare(Preferences.trayDoubleClick, "mirror")
            compare(sheet.opened, false, "picking closes the sheet")
            compare(Preferences.trayLeftClick, "open", "the left-click keeps its choice")
            compare(Preferences.trayMiddleClick, "none", "the middle-click keeps its choice")
            tryCompare(sheet, "visible", false)

            openFor(rows.middleDoubleClickRow)
            choose("page:deck")
            compare(Preferences.trayMiddleDoubleClick, "page:deck")
            compare(Preferences.trayDoubleClick, "mirror")
        }

        function test_closing_the_sheet_keeps_the_choice() {
            openFor(rows.leftClickRow)
            keyClick(Qt.Key_Escape)
            tryCompare(sheet, "opened", false)
            compare(Preferences.trayLeftClick, "open")
            // A pick after closing goes nowhere.
            sheet.pick("shelf")
            compare(Preferences.trayLeftClick, "open")
        }

        function test_the_menu_is_only_offered_where_a_click_can_open_it() {
            rows.menuOffered = false
            compare(values().indexOf("menu"), -1)
            verify(rows.leftClickRow.description.indexOf("Some panels") >= 0, rows.leftClickRow.description)
            // A menu saved on a PC that offered it shows as doing nothing.
            Preferences.trayMiddleClick = "menu"
            compare(rows.shown(Preferences.trayMiddleClick), "none")
            compare(buttonIn(rows.middleClickRow).text, "Nothing")
            openFor(rows.middleClickRow)
            compare(sheet.current, "none")
            compare(sheet.optionFor("menu"), null)
            sheet.close()
            tryCompare(sheet, "visible", false)
            rows.menuOffered = true
            compare(rows.shown(Preferences.trayMiddleClick), "menu")
        }

        function test_the_media_icon_rows_say_which_icon_and_offer_the_same_actions() {
            compare(mediaRows.leftClickRow.title, "Media icon left-click")
            compare(mediaRows.doubleClickRow.title, "Media icon double-click")
            compare(mediaRows.middleClickRow.title, "Media icon middle-click")
            compare(mediaRows.middleDoubleClickRow.title, "Media icon middle double-click")
            compare(mediaRows.actions.map((a) => a.value), values())
            compare(rows.labelFor("previous"), "Previous track")
            compare(rows.labelFor("next"), "Next track")
            compare(rows.labelFor("player_app"), "Open the player's app")
            compare(mediaRows.leftClickRow.newKey, "media-tray-clicks")
            compare(mediaRows.middleDoubleClickRow.newKey, "", "one New pill for the media icon's clicks")
        }

        function test_the_media_icon_shows_its_own_choices() {
            compare(buttonIn(mediaRows.leftClickRow).text, "Play or pause")
            compare(buttonIn(mediaRows.doubleClickRow).text, "Play or pause")
            compare(buttonIn(mediaRows.middleClickRow).text, "Next track")
            compare(buttonIn(mediaRows.middleDoubleClickRow).text, "Previous track")
            compare(buttonIn(rows.leftClickRow).text, "Open NectarLink", "the main icon keeps its own")
        }

        function test_choosing_for_the_media_icon_leaves_the_main_one_alone() {
            mediaRows.choose("left", "player_app")
            mediaRows.choose("double", "flyout")
            mediaRows.choose("middle", "previous")
            mediaRows.choose("middle_double", "none")
            compare(Preferences.mediaTrayLeftClick, "player_app")
            compare(Preferences.mediaTrayDoubleClick, "flyout")
            compare(Preferences.mediaTrayMiddleClick, "previous")
            compare(Preferences.mediaTrayMiddleDoubleClick, "none")
            compare(Preferences.trayLeftClick, "open")
            compare(Preferences.trayDoubleClick, "open")
            compare(Preferences.trayMiddleClick, "none")
            compare(Preferences.trayMiddleDoubleClick, "none")

            openFor(mediaRows.middleClickRow)
            compare(sheet.current, "previous")
            choose("next")
            compare(Preferences.mediaTrayMiddleClick, "next")
            compare(Preferences.trayMiddleClick, "none")
        }

        // One length for every skip, asked for once and only where a click skips (#1830).
        function test_how_far_a_skip_goes_shows_with_the_first_click_that_skips() {
            verify(!rows.skipByRow.visible)
            verify(!mediaRows.skipByRow.visible)
            const plain = rows.height

            mediaRows.choose("double", "skip_forward")
            verify(!rows.skipByRow.visible)
            verify(mediaRows.skipByRow.visible)
            rows.choose("middle", "skip_back")
            compare(buttonIn(rows.middleClickRow).text, "Skip back")
            verify(rows.skipByRow.visible)
            tryVerify(() => rows.height > plain)
            verify(!mediaRows.skipByRow.visible, "one row for both icons")
            // The main icon's rows are gone while it's hidden.
            Preferences.hideTrayIcon = true
            verify(mediaRows.skipByRow.visible)
            Preferences.hideTrayIcon = false

            const picks = []
            const find = (node) => {
                for (const c of node.children) {
                    if (c.options !== undefined && c.picked !== undefined)
                        picks.push(c)
                    else
                        find(c)
                }
            }
            find(rows.skipByRow)
            compare(picks.length, 1)
            compare(picks[0].options.map((o) => o.label), ["5 s", "10 s", "15 s", "30 s"])
            compare(picks[0].selectedIndex, 1)
            picks[0].picked("30")
            compare(Preferences.skipSeconds, 30)
            compare(picks[0].selectedIndex, 3)

            rows.choose("middle", "none")
            mediaRows.choose("double", "next")
            verify(!rows.skipByRow.visible && !mediaRows.skipByRow.visible)
            tryCompare(rows, "height", plain)
        }

        function test_the_double_clicks_say_why_one_click_can_wait() {
            verify(rows.doubleClickRow.description.indexOf("takes a moment longer") >= 0, rows.doubleClickRow.description)
            verify(rows.middleDoubleClickRow.description.indexOf("takes a moment longer") >= 0, rows.middleDoubleClickRow.description)
        }
    }
}
