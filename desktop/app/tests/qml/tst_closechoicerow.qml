// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Settings › General › When closing the window (#814): it replaces the old
// Stay in system tray switch, on the same setting, and answers the
// first-close question too.
Item {
    id: root
    width: 640
    height: 200

    CloseChoiceRow {
        id: row
        width: parent.width
    }

    TestCase {
        name: "CloseChoiceRow"
        when: windowShown

        // Rows that just changed are laid out before the next frame: a click
        // before that lands where the item was.
        function clickSettled(item) {
            waitForPolish(item.Window.window)
            mouseClick(item)
        }

        function init() {
            row.trayAvailable = true
            Preferences.closeToTray = true
            Preferences.closeChoiceMade = false
        }

        function test_follows_the_old_switch_setting() {
            compare(row.value, "keep")
            Preferences.closeToTray = false
            compare(row.value, "quit")
        }

        function test_choosing_saves_and_answers_the_first_close() {
            row.choose("quit")
            verify(!Preferences.closeToTray)
            verify(Preferences.closeChoiceMade, "the first close won't ask any more")
            row.choose("keep")
            verify(Preferences.closeToTray)
        }

        function test_a_click_on_quit_chooses_it() {
            let quitOption = null
            const find = (item) => {
                for (let i = 0; i < item.children.length; i++) {
                    const c = item.children[i]
                    if (c.Accessible.name === "Quit" && c.Accessible.role === Accessible.PageTab)
                        quitOption = c
                    find(c)
                }
            }
            find(row)
            verify(quitOption !== null)
            clickSettled(quitOption)
            verify(!Preferences.closeToTray)
            verify(Preferences.closeChoiceMade)
        }

        function test_without_a_tray_closing_can_only_quit() {
            row.trayAvailable = false
            compare(row.value, "quit", "shown as Quit whatever is saved")
            verify(row.description.indexOf("no system tray") >= 0, row.description)
            row.choose("keep")
            verify(Preferences.closeToTray, "nothing changes")
            verify(!Preferences.closeChoiceMade)
        }

        function test_the_old_name_still_finds_it() {
            verify(row.searchKeywords.indexOf("Stay in system tray") >= 0)
        }
    }
}
