// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Quick actions at the Small size (#1084): one row of same-size tiles, each
// an icon with its name under it, folding evenly onto more rows when the
// card is narrow, and run from the keyboard.
//
// How wide a name is depends on the fonts the test finds (none makes every
// character a box as wide as the font size), so a name that has to wrap in a
// certain way is made to measure.
Item {
    id: root
    width: 640
    height: 400

    property var names: []
    property var activeOn: []
    property var unavailable: []
    property string lastClicked: ""
    property int clickCount: 0

    QuickActionStrip {
        id: strip
        x: 10
        y: 10
        width: 480
        model: root.names
        delegate: QuickActionTile {
            required property string modelData
            width: strip.tileWidth
            height: strip.tileHeight
            iconPath: Icons.send
            label: modelData
            checkable: true
            active: root.activeOn.indexOf(modelData) >= 0
            available: root.unavailable.indexOf(modelData) < 0
            onClicked: {
                root.lastClicked = modelData
                root.clickCount++
            }
        }
    }

    FontMetrics { id: metrics }

    TestCase {
        name: "QuickActionStrip"
        when: windowShown

        function init() {
            Preferences.theme = "bloom"
            Preferences.textSize = 100
            strip.width = 480
            root.activeOn = []
            root.unavailable = []
            root.lastClicked = ""
            root.clickCount = 0
            show(["Ab", "Cd", "Ef"])
        }

        function cleanup() {
            Preferences.theme = "bloom"
            Preferences.textSize = 100
        }

        // A fresh array, so the tiles are made again.
        function show(list) {
            root.names = list.slice()
            tryCompare(strip, "count", list.length)
            waitForRendering(strip, 500)
        }

        function tiles() {
            const out = []
            for (let i = 0; i < strip.count; i++)
                out.push(strip.itemAt(i))
            return out
        }

        // The tiles' tops, one per row.
        function rowTops() {
            const tops = []
            for (const t of tiles()) {
                if (tops.indexOf(t.y) < 0)
                    tops.push(t.y)
            }
            return tops
        }

        function test_one_row_of_same_size_tiles() {
            show(["Ab", "Cd", "Ef", "Gh", "Ij", "Kl"])
            const all = tiles()
            compare(rowTops().length, 1, "one row")
            for (const t of all) {
                compare(t.width, all[0].width, "the same width")
                compare(t.height, all[0].height, "the same height")
            }
            verify(all[0].width >= strip.minTileWidth)
            const last = all[all.length - 1]
            verify(Math.abs(last.x + last.width - strip.width) < 1, "the row fills the card: " + (last.x + last.width))
            compare(strip.height, all[0].height, "the strip is one tile tall")
        }

        function test_the_name_sits_under_the_icon() {
            const t = tiles()[0]
            const icon = t.iconItem.mapToItem(t, 0, 0)
            const label = t.labelItem.mapToItem(t, 0, 0)
            verify(label.y >= icon.y + t.iconItem.height, "the name is under the icon")
            const iconMiddle = icon.x + t.iconItem.width / 2
            const labelMiddle = label.x + t.labelItem.width / 2
            verify(Math.abs(iconMiddle - labelMiddle) <= 1, "both centred on the tile")
            verify(Math.abs(iconMiddle - t.width / 2) <= 1, "in the middle of the tile")
            compare(t.labelItem.text, "Ab")
            compare(t.labelItem.lineCount, 1)
        }

        // Three 8-letter words in a 97 px tile: a word a line, cut at two.
        function test_a_long_name_takes_two_lines_then_ends() {
            strip.width = 200
            show(["Ab", "Abcdefgh Abcdefgh Abcdefgh"])
            const [shortTile, longTile] = tiles()
            compare(rowTops().length, 1)
            compare(longTile.labelItem.lineCount, 2, "two lines at most")
            verify(longTile.labelItem.truncated, "and the rest is cut")
            verify(longTile.labelItem.width <= longTile.width, "inside its tile")
            compare(longTile.Accessible.name, "Abcdefgh Abcdefgh Abcdefgh", "the full name is still read out")
            compare(shortTile.labelItem.lineCount, 1)
            verify(shortTile.implicitHeight < longTile.implicitHeight)
            compare(shortTile.height, longTile.height, "the row stays even")
            compare(strip.tileHeight, Math.ceil(longTile.implicitHeight))
        }

        function test_a_name_that_fits_two_lines_isnt_cut() {
            // Two 117 px tiles: a word a line, as each takes over half of one.
            strip.width = 240
            show(["Ab", "Cd"])
            metrics.font = tiles()[1].labelItem.font
            let word = "Ab"
            while (metrics.advanceWidth(word) < tiles()[1].width * 0.6)
                word += "c"
            const name = word + " " + word
            // One tile takes the whole width, so this fits on one line.
            strip.width = 240
            show([name])
            compare(tiles()[0].labelItem.lineCount, 1)
            show(["Ab", name])
            const longTile = tiles()[1]
            compare(longTile.labelItem.lineCount, 2)
            verify(!longTile.labelItem.truncated)
        }

        function test_folds_evenly_when_narrow_data() {
            return [
                // 78 px a tile with its gap: 4 fit in 360, so two rows of 4.
                { tag: "8 in 360", count: 8, width: 360, rows: 2, columns: 4 },
                // 5 fit in 420, but 4 and 4 is even.
                { tag: "8 in 420", count: 8, width: 420, rows: 2, columns: 4 },
                { tag: "7 in 420", count: 7, width: 420, rows: 2, columns: 4 },
                { tag: "6 in 480", count: 6, width: 480, rows: 1, columns: 6 },
                { tag: "3 in 100", count: 3, width: 100, rows: 3, columns: 1 }
            ]
        }

        function test_folds_evenly_when_narrow(data) {
            strip.width = data.width
            const list = ["Ab", "Cd", "Ef", "Gh", "Ij", "Kl", "Mn", "Op"].slice(0, data.count)
            show(list)
            compare(strip.rows, data.rows)
            compare(strip.columns, data.columns)
            compare(rowTops().length, data.rows)
            const all = tiles()
            for (const t of all) {
                compare(t.width, all[0].width, "every tile the same width")
                compare(t.height, all[0].height, "and height")
            }
            const firstRow = all.filter(t => t.y === all[0].y)
            compare(firstRow.length, data.columns)
        }

        // Bigger text wants wider tiles, so the row folds sooner.
        function test_bigger_text_folds_sooner() {
            show(["Ab", "Cd", "Ef", "Gh", "Ij", "Kl"])
            compare(strip.rows, 1)
            Preferences.textSize = 150
            compare(strip.minTileWidth, 108)
            tryCompare(strip, "rows", 2)
            compare(strip.columns, 3)
            for (const t of tiles())
                verify(t.width >= strip.minTileWidth)
        }

        function test_tab_moves_between_tiles_and_skips_unavailable() {
            root.unavailable = ["Cd"]
            const [a, b, c] = tiles()
            verify(!b.activeFocusOnTab, "a greyed-out action isn't on the Tab order")
            a.forceActiveFocus(Qt.TabFocusReason)
            verify(a.activeFocus)
            verify(Theme.focusVisible(a), "the focus ring shows")
            keyClick(Qt.Key_Tab)
            verify(c.activeFocus, "Tab skips the unavailable one")
            keyClick(Qt.Key_Backtab, Qt.ShiftModifier)
            verify(a.activeFocus)
        }

        function test_space_and_enter_run_it() {
            const [a] = tiles()
            a.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Space)
            compare(root.clickCount, 1)
            compare(root.lastClicked, "Ab")
            keyClick(Qt.Key_Return)
            compare(root.clickCount, 2)
            keyClick(Qt.Key_Enter)
            compare(root.clickCount, 3)
        }

        function test_a_click_runs_it() {
            const b = tiles()[1]
            mouseClick(b, b.width / 2, b.height / 2)
            compare(root.clickCount, 1)
            compare(root.lastClicked, "Cd")
        }

        function test_an_unavailable_one_does_nothing() {
            root.unavailable = ["Ab"]
            const a = tiles()[0]
            mouseClick(a, a.width / 2, a.height / 2)
            a.forceActiveFocus()
            keyClick(Qt.Key_Space)
            compare(root.clickCount, 0)
            compare(a.Accessible.description, "When connected", "it says why")
        }

        function test_a_locked_one_says_what_unlocks_it() {
            root.unavailable = ["Ab"]
            const a = tiles()[0]
            verify(!a.locked)
            a.feature = { state: "locked", action: "enableAddon" }
            verify(a.locked, "the lock shows")
            compare(a.Accessible.description, "Add-on")
        }

        function test_reads_out_its_name_and_whether_it_is_on() {
            root.activeOn = ["Cd"]
            const [a, b] = tiles()
            compare(a.Accessible.name, "Ab")
            compare(a.Accessible.role, Accessible.Button)
            verify(a.Accessible.checkable)
            verify(!a.Accessible.checked)
            verify(b.Accessible.checked, "on")
            a.checkable = false
            verify(!a.Accessible.checkable)
        }

        function test_on_is_lit_and_filled_data() {
            return [
                { tag: "Bloom", theme: "bloom" },
                { tag: "Graphite", theme: "graphite" }
            ]
        }

        function test_on_is_lit_and_filled(data) {
            Preferences.theme = data.theme
            root.activeOn = ["Cd"]
            const [off, on] = tiles()
            verify(on.iconItem.filled, "the glyph fills")
            verify(!off.iconItem.filled)
            verify(!Qt.colorEqual(on.fillColor, off.fillColor), "the tile lights up")
            verify(!Qt.colorEqual(on.contentColor, on.fillColor), "its ink stands out")
            const lit = data.theme === "graphite" ? Theme.surfaceContent : Theme.primary
            verify(Qt.colorEqual(on.fillColor, lit), "as the phone's toggles are: " + on.fillColor)
        }
    }
}
