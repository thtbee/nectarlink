// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Settings › General › Media tray icon (#911): off by default, a switch that
// turns it on, and a second switch, shown only while it's on, that keeps it
// when nothing plays, with what each click on it does (#1100) and, on
// Windows, whether resting the pointer on it opens Now playing (#1241).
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
            Preferences.mediaTrayHover = "flyout"
            Preferences.mediaTrayWheel = "none"
            rows.hoverAvailable = true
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

        function hoverOption(label) {
            return findNamed(rows.hoverRow, Accessible.PageTab, label)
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

        function test_hover_shows_while_the_icon_is_on_with_now_playing_picked() {
            verify(!rows.hoverRow.visible, "hidden with the icon off")
            Preferences.mediaTray = true
            waitForPolish(rows)
            verify(rows.hoverRow.visible)
            compare(rows.hoverRow.title, "Media icon hover")
            compare(rows.hoverRow.newKey, "media-tray-hover")
            verify(hoverOption("Off") !== null)
            verify(hoverOption("Now playing") !== null)
            verify(hoverOption("Now playing").Accessible.selected, "on by default, as before the setting")
            verify(!hoverOption("Off").Accessible.selected)
        }

        function test_picking_off_saves_it_apart_from_the_main_icon() {
            Preferences.mediaTray = true
            waitForPolish(rows)
            const mainHover = Preferences.trayHover
            mouseClick(hoverOption("Off"))
            compare(Preferences.mediaTrayHover, "off")
            verify(hoverOption("Off").Accessible.selected)
            compare(Preferences.trayHover, mainHover, "the main icon's hover is its own")
            mouseClick(hoverOption("Now playing"))
            compare(Preferences.mediaTrayHover, "flyout")
        }

        function test_the_wheel_does_nothing_until_skipping_is_picked() {
            verify(!rows.wheelRow.visible, "hidden with the icon off")
            Preferences.mediaTray = true
            waitForPolish(rows)
            verify(rows.wheelRow.visible)
            const option = (label) => findNamed(rows.wheelRow, Accessible.PageTab, label)
            verify(option("Nothing").Accessible.selected, "as before the setting")
            mouseClick(option("Skip in the track"))
            compare(Preferences.mediaTrayWheel, "skip")
            verify(option("Skip in the track").Accessible.selected)
            compare(Preferences.trayWheel, "none", "the main icon's wheel is its own")
            mouseClick(option("Nothing"))
            compare(Preferences.mediaTrayWheel, "none")
        }

        function test_no_hover_row_where_tray_icons_have_no_hover() {
            // Linux: Qt's tray icons don't report hover.
            rows.hoverAvailable = false
            Preferences.mediaTray = true
            waitForPolish(rows)
            verify(!rows.hoverRow.visible)
            verify(rows.keepVisible)
            verify(rows.clickRows.visible, "the clicks still show")
            verify(rows.wheelRow.visible, "and the wheel, which panels report")
        }

        function test_the_description_leaves_the_clicks_to_their_rows() {
            let row = null
            for (let i = 0; i < rows.children.length; i++)
                if (rows.children[i].objectName === "media-tray")
                    row = rows.children[i]
            verify(row !== null)
            verify(row.description.indexOf("A second tray icon") === 0 && row.description.indexOf("click") < 0, row.description)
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
