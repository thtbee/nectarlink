// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// Settings › General › Media tray icon (#911): off by default, a switch that
// turns it on, and a second switch, shown only while it's on, that keeps it
// when nothing plays, with what each click on it does (#1100).
Item {
    id: root
    width: 640
    height: 720

    MediaTrayRows {
        id: rows
        width: parent.width
        picker: sheet
    }

    TrayActionSheet { id: sheet }

    TestCase {
        name: "MediaTrayRows"
        when: windowShown

        function init() {
            Preferences.mediaTray = false
            Preferences.mediaTrayKeep = false
        }

        function toggleNamed(name) {
            let found = null
            const find = (item) => {
                for (let i = 0; i < item.children.length; i++) {
                    const c = item.children[i]
                    if (c.Accessible.role === Accessible.CheckBox && c.Accessible.name === name)
                        found = c
                    find(c)
                }
            }
            find(rows)
            return found
        }

        function test_off_by_default_with_no_keep_switch() {
            const main = toggleNamed("Media tray icon")
            verify(main !== null)
            verify(!main.checked)
            verify(!rows.keepVisible, "the keep switch waits until the icon is on")
        }

        function test_the_switch_turns_it_on_and_off() {
            const main = toggleNamed("Media tray icon")
            mouseClick(main)
            verify(Preferences.mediaTray)
            verify(main.checked)
            verify(rows.keepVisible)
            mouseClick(main)
            verify(!Preferences.mediaTray)
            verify(!rows.keepVisible)
        }

        function test_keep_it_when_nothing_plays() {
            Preferences.mediaTray = true
            // The column places the switch it just showed on its next polish.
            waitForPolish(rows)
            const keep = toggleNamed("Keep it when nothing plays")
            verify(keep !== null)
            verify(!keep.checked)
            mouseClick(keep)
            verify(Preferences.mediaTrayKeep)
            verify(Preferences.mediaTray, "the icon stays on")
            mouseClick(keep)
            verify(!Preferences.mediaTrayKeep)
        }

        function test_the_clicks_show_while_the_icon_is_on() {
            verify(!rows.clickRows.visible, "hidden with the icon off")
            Preferences.mediaTray = true
            waitForPolish(rows)
            verify(rows.clickRows.visible)
            verify(rows.clickRows.media, "the media icon's own clicks")
            compare(rows.clickRows.picker, sheet)
            compare(rows.clickRows.middleDoubleClickRow.title, "Media icon middle double-click")
        }

        function test_the_description_says_what_the_clicks_do() {
            let row = null
            for (let i = 0; i < rows.children.length; i++)
                if (rows.children[i].objectName === "media-tray")
                    row = rows.children[i]
            verify(row !== null)
            verify(row.description.indexOf("double middle-click for the one before") >= 0, row.description)
        }

        function test_it_is_marked_new_and_found_by_search_words() {
            let row = null
            for (let i = 0; i < rows.children.length; i++)
                if (rows.children[i].objectName === "media-tray")
                    row = rows.children[i]
            verify(row !== null)
            compare(row.newKey, "media-tray")
            verify(row.searchKeywords.indexOf("Media controls") >= 0)
        }
    }
}
