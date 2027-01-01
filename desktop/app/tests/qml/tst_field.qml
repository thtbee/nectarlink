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
    // The letters the app draws Arabic and Persian with, whatever this machine has.
    FontLoader { id: letters; source: Qt.resolvedUrl("../../../../assets/fonts/VazirmatnNL.ttf") }
    // As a search box has it: as tall as its line, in the middle.
    component Typed: Rectangle {
        property alias field: typed
        width: 200
        height: 40
        color: "white"
        Field {
            id: typed
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            color: "black"
        }
    }
    Typed { id: search; y: 200 }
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
            search.field.text = ""
            search.field.clip = true
            Preferences.uiLanguage = "en"
            Preferences.fontFamily = ""
        }

        function test_letters_that_reach_below_the_line_arent_cut_data() {
            return [
                { tag: "Persian", language: "fa", text: "چچ ج ع ح" },
                { tag: "Arabic", language: "ar", text: "ي في ج ع" },
                { tag: "Persian in an English app", language: "en", text: "چچ ج ع ح" },
            ]
        }
        function test_letters_that_reach_below_the_line_arent_cut(row) {
            tryCompare(letters, "status", FontLoader.Ready)
            Preferences.uiLanguage = row.language
            Preferences.fontFamily = letters.name
            compare(search.field.font.family, letters.name)
            search.field.text = row.text
            search.field.clip = false
            const lineEnd = Math.ceil(search.field.y + search.field.topPadding + search.field.contentHeight)
            tryVerify(() => inkBelow(grabImage(search), lineEnd), 1000, "they reach below the line")
            const whole = grabImage(search)
            search.field.clip = true
            waitForRendering(search, 200)
            verify(grabImage(search).equals(whole), "the same with its edge")
        }
        // Whether anything is drawn from row `y` down.
        function inkBelow(picture, y) {
            for (; y < picture.height; y++) {
                for (let x = 0; x < picture.width; x++) {
                    if (picture.red(x, y) < 200)
                        return true
                }
            }
            return false
        }

        function test_other_languages_have_the_box_they_had() {
            compare(search.field.implicitHeight, search.field.contentHeight)
            search.field.text = "Größe жук 你好"
            compare(search.field.implicitHeight, search.field.contentHeight)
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
