// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Field and FieldArea: Tab reaches a text box and leaves it again, and a
// sheet scrolls to what Tab lands on.
Item {
    id: root
    width: 500
    height: 400

    Row {
        Button { id: before; text: "Before" }
        Field { id: line; width: 100; hint: "Name" }
        FieldArea { id: area; width: 100; hint: "Note" }
        Button { id: after; text: "After" }
    }
    Sheet {
        id: sheet
        Column {
            width: parent.width
            spacing: 10
            Field { id: first; width: parent.width; hint: "First" }
            Item { width: 1; height: 900 }
            Field { id: last; width: parent.width; hint: "Last" }
            Button { id: done; text: "Done" }
        }
    }
    // Every sheet with something to type in: its box is in the Tab order.
    DeckPageNameSheet { id: pageName; page: root }
    RelaySheet { id: relays }
    OpenLinkSheet { id: openLink }

    TestCase {
        name: "Field"
        when: windowShown

        function cleanup() {
            for (const s of [sheet, pageName, relays, openLink])
                s.close()
            line.text = ""
            area.text = ""
        }

        function test_tab_goes_through_text_boxes() {
            before.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Tab)
            verify(line.activeFocus)
            keyClick(Qt.Key_Tab)
            verify(area.activeFocus)
            keyClick(Qt.Key_Tab)
            verify(after.activeFocus, "Tab leaves the box of several lines")
            compare(area.text, "")
            keyClick(Qt.Key_Backtab)
            verify(area.activeFocus)
            keyClick(Qt.Key_Backtab)
            verify(line.activeFocus)
        }

        function test_the_hint_names_the_box_and_leaves_when_typing() {
            compare(line.Accessible.name, "Name")
            line.forceActiveFocus()
            keyClick(Qt.Key_X)
            compare(line.text, "x")
            verify(!Theme.hintShown(line))
        }

        function test_a_tall_sheet_scrolls_to_the_focus() {
            sheet.open()
            const flick = findChild(sheet, "sheetFlick")
            tryVerify(() => flick.contentHeight > flick.height)
            first.forceActiveFocus(Qt.TabFocusReason)
            compare(flick.contentY, 0)
            keyClick(Qt.Key_Tab)
            verify(last.activeFocus)
            const top = last.mapToItem(flick, 0, 0).y
            verify(top >= 0 && top + last.height <= flick.height, "in view at " + top)
            keyClick(Qt.Key_Tab)
            verify(done.activeFocus)
            keyClick(Qt.Key_Tab)
            verify(first.activeFocus)
            compare(flick.contentY, 0)
        }

        function test_sheets_have_their_box_in_the_tab_order() {
            for (const s of [pageName, relays, openLink]) {
                s.open()
                const stops = []
                s.collectStops(findChild(s, "sheetBody"), stops)
                verify(stops.some((i) => i.cursorPosition !== undefined), String(s))
                s.close()
            }
        }
    }
}
