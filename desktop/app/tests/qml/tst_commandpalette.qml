// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The palette shows which result Enter runs, and only the arrow keys or a
// pointer that really moves change it.
Item {
    id: root
    width: 900
    height: 700

    Loader {
        id: loader
        anchors.fill: parent
        active: false
        sourceComponent: CommandPalette {}
    }

    TestCase {
        name: "CommandPalette"
        when: windowShown

        function fill(count, prefix) {
            const results = []
            for (let i = 0; i < count; i++)
                results.push({ id: prefix + i, title: prefix + i, subtitle: "" })
            PaletteResults.setResults(results)
        }
        function row(index) { return findChild(loader.item, "commandPaletteRow_" + index) }

        function open() {
            loader.active = true
            tryVerify(() => row(0) !== null)
            return loader.item
        }
        function cleanup() {
            loader.active = false
            PaletteResults.clear()
        }

        function test_the_first_result_is_marked() {
            fill(5, "a")
            open()
            verify(row(0).selected)
            verify(row(0).Accessible.selected)
            verify(!row(1).selected)
            const mark = findChild(loader.item, "commandPaletteMark")
            compare(mark.color, Theme.secondaryContainer)
            compare(mark.y, row(0).y)
            keyClick(Qt.Key_Down)
            verify(row(1).selected)
            verify(!row(0).selected)
            compare(mark.y, row(1).y)
            compare(mark.height, row(1).height)
            keyClick(Qt.Key_Up)
            keyClick(Qt.Key_Up)
            compare(loader.item.selectedIndex, 4, "round to the last one")
        }

        function test_a_resting_pointer_does_not_take_the_selection() {
            fill(20, "a")
            mouseMove(root, 450, 330)
            const palette = open()
            wait(Theme.fadeFast + 50)
            compare(palette.selectedIndex, 0)
            const seen = []
            for (let i = 0; i < 12; i++) {
                keyClick(Qt.Key_Down)
                wait(20)
                seen.push(palette.selectedIndex)
            }
            compare(seen, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12])
            // Typing brings new rows under the pointer: Enter still runs the best match.
            keyClick(Qt.Key_L)
            fill(12, "b")
            wait(50)
            compare(palette.selectedIndex, 0)
        }

        function test_a_moving_pointer_selects() {
            fill(6, "a")
            const palette = open()
            wait(Theme.fadeFast + 50)
            const spot = row(2).mapToItem(root, 40, 20)
            mouseMove(root, spot.x, spot.y)
            mouseMove(root, spot.x + 3, spot.y + 2)
            tryCompare(palette, "selectedIndex", 2)
        }
    }
}
