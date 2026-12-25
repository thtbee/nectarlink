// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Settings › Calls › Media during calls (#1090): Pause, Lower the volume or
// Nothing, Pause by default as before, and a switch, on by default and shown
// unless it's Nothing, that leaves media alone for calls the phone keeps quiet.
Item {
    id: root
    width: 640
    height: 360

    CallMediaRows {
        id: rows
        width: parent.width
    }

    TestCase {
        name: "CallMediaRows"
        when: windowShown

        // Rows that just changed are laid out before the next frame: a click
        // before that lands where the item was.
        function clickSettled(item) {
            waitForPolish(item.Window.window)
            mouseClick(item)
        }

        function init() {
            rows.canPause = true
            Preferences.callMedia = "pause"
            Preferences.callMediaSkipQuiet = true
        }

        function test_without_local_players_pause_is_inert_but_preserved() {
            rows.canPause = false
            compare(rows.options.map(o => o.value), ["lower", "nothing"])
            verify(option("Nothing").Accessible.selected)
            verify(!rows.quietRow.visible)
            compare(Preferences.callMedia, "pause")
            clickSettled(option("Lower the volume"))
            compare(Preferences.callMedia, "lower")
            verify(rows.quietRow.visible)
        }

        // The first item under `item` with this accessible role and name.
        function findNamed(item, role, name) {
            let found = null
            const find = (node) => {
                for (let i = 0; i < node.children.length && !found; i++) {
                    const c = node.children[i]
                    if (c.Accessible.role === role && c.Accessible.name === name)
                        found = c
                    else
                        find(c)
                }
            }
            find(item)
            return found
        }

        function option(label) {
            return findNamed(rows.mediaRow, Accessible.PageTab, label)
        }

        function test_three_choices_with_pause_picked() {
            compare(rows.options.map((o) => o.value), ["pause", "lower", "nothing"])
            compare(rows.mediaRow.title, "Media during calls")
            for (const label of ["Pause", "Lower the volume", "Nothing"])
                verify(option(label) !== null, label)
            verify(option("Pause").Accessible.selected)
            verify(!option("Lower the volume").Accessible.selected)
        }

        function test_picking_saves_the_choice() {
            clickSettled(option("Lower the volume"))
            compare(Preferences.callMedia, "lower")
            verify(option("Lower the volume").Accessible.selected)
            clickSettled(option("Nothing"))
            compare(Preferences.callMedia, "nothing")
            clickSettled(option("Pause"))
            compare(Preferences.callMedia, "pause")
        }

        function test_quiet_calls_are_left_alone_unless_turned_off() {
            verify(rows.quietRow.visible)
            compare(rows.quietRow.title, "Not for calls my phone keeps quiet")
            const toggle = findNamed(rows.quietRow, Accessible.CheckBox, rows.quietRow.title)
            verify(toggle !== null)
            verify(toggle.checked, "on by default")
            clickSettled(toggle)
            verify(!Preferences.callMediaSkipQuiet)
            clickSettled(toggle)
            verify(Preferences.callMediaSkipQuiet)
        }

        function test_nothing_hides_the_quiet_switch() {
            Preferences.callMedia = "nothing"
            verify(!rows.quietRow.visible, "nothing to leave alone")
            Preferences.callMedia = "lower"
            verify(rows.quietRow.visible)
        }

        function test_it_is_marked_new_and_found_by_its_old_name() {
            compare(rows.mediaRow.newKey, "call-media")
            verify(rows.mediaRow.searchKeywords.indexOf("Pause media during calls") >= 0)
        }
    }
}
