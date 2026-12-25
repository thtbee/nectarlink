// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Quit NectarLink at the foot of the Settings rail (#814): a button that asks
// to quit, by mouse or keyboard, and that search can point at without quitting.
Item {
    id: root
    width: 260
    height: 120

    QuitRow {
        id: row
        width: 232
    }

    TestCase {
        name: "QuitRow"
        when: windowShown

        function init() {
            AppController.quitAppCalls = 0
            AppController.quitNowCalls = 0
        }

        function test_a_click_asks_to_quit() {
            mouseClick(row)
            compare(AppController.quitAppCalls, 1)
            compare(AppController.quitNowCalls, 0, "it asks; the quit flow decides")
        }

        function test_enter_and_space_ask_to_quit() {
            row.forceActiveFocus()
            keyClick(Qt.Key_Return)
            keyClick(Qt.Key_Space)
            compare(AppController.quitAppCalls, 2)
        }

        function test_it_is_announced_as_a_button() {
            compare(row.Accessible.role, Accessible.Button)
            compare(row.Accessible.name, "Quit NectarLink")
            compare(row.Accessible.description, "Stop running on this PC until you open it again")
        }

        function test_search_focuses_it_without_quitting() {
            row.flash()
            verify(row.activeFocus)
            compare(AppController.quitAppCalls, 0)
        }

        function test_it_shows_the_shortcut() {
            compare(row.shortcutText, Qt.platform.os === "osx" ? "⌘Q" : "Ctrl+Q")
        }
    }
}
