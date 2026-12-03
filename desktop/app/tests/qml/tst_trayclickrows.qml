// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// Settings › General › tray clicks (#914): left-click, double-click and
// middle-click each pick what they do, and the tray menu is only offered
// where a click can open it.
Item {
    id: root
    width: 720
    height: 900

    TrayClickRows {
        id: rows
        width: parent.width
    }

    TestCase {
        name: "TrayClickRows"
        when: windowShown

        function init() {
            rows.menuOffered = true
            Preferences.trayLeftClick = "open"
            Preferences.trayDoubleClick = "open"
            Preferences.trayMiddleClick = "none"
        }

        function optionIn(item, label) {
            let found = null
            const find = (node) => {
                for (let i = 0; i < node.children.length && !found; i++) {
                    const c = node.children[i]
                    if (c.Accessible.name === label && c.Accessible.role === Accessible.PageTab)
                        found = c
                    else
                        find(c)
                }
            }
            find(item)
            return found
        }

        function values() {
            return rows.actions.map((a) => a.value)
        }

        function test_every_action_is_offered_on_every_click() {
            compare(values(), ["open", "flyout", "shelf", "send_files", "mirror", "menu", "play_pause", "none"])
            for (const row of [rows.leftClickRow, rows.doubleClickRow, rows.middleClickRow]) {
                verify(optionIn(row, "Mirror screen") !== null, row.title)
                verify(optionIn(row, "Nothing") !== null, row.title)
            }
        }

        function test_the_three_rows_say_which_click() {
            compare(rows.leftClickRow.title, "Tray left-click")
            compare(rows.doubleClickRow.title, "Tray double-click")
            compare(rows.middleClickRow.title, "Tray middle-click")
        }

        function test_choosing_saves_each_click_on_its_own() {
            rows.choose("left", "flyout")
            rows.choose("double", "send_files")
            rows.choose("middle", "play_pause")
            compare(Preferences.trayLeftClick, "flyout")
            compare(Preferences.trayDoubleClick, "send_files")
            compare(Preferences.trayMiddleClick, "play_pause")
        }

        function test_a_click_on_an_option_picks_it_for_that_row_only() {
            const mirror = optionIn(rows.doubleClickRow, "Mirror screen")
            verify(mirror !== null)
            mouseClick(mirror)
            compare(Preferences.trayDoubleClick, "mirror")
            compare(Preferences.trayLeftClick, "open", "the left-click keeps its choice")
            compare(Preferences.trayMiddleClick, "none", "the middle-click keeps its choice")

            const menu = optionIn(rows.middleClickRow, "Tray menu")
            verify(menu !== null)
            mouseClick(menu)
            compare(Preferences.trayMiddleClick, "menu")
        }

        function test_the_menu_is_only_offered_where_a_click_can_open_it() {
            rows.menuOffered = false
            compare(values().indexOf("menu"), -1)
            verify(optionIn(rows.leftClickRow, "Tray menu") === null)
            verify(rows.leftClickRow.description.indexOf("Some panels") >= 0, rows.leftClickRow.description)
            // A menu saved on a PC that offered it shows as doing nothing.
            Preferences.trayMiddleClick = "menu"
            compare(rows.shown(Preferences.trayMiddleClick), "none")
            rows.menuOffered = true
            compare(rows.shown(Preferences.trayMiddleClick), "menu")
        }

        function test_the_double_click_says_why_one_click_can_wait() {
            verify(rows.doubleClickRow.description.indexOf("waits a moment") >= 0, rows.doubleClickRow.description)
        }
    }
}
