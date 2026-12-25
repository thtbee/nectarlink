// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A click on a sheet is the sheet's alone (#1309): Home's Choose what it
// shows sheet let a click on a row also reach the Home button under it, which
// then did its own thing. The page under the sheet has a Button (a MouseArea)
// and a TapHandler, as Home's buttons and cards do, and no click on the
// sheet, on its card or its scrim, may reach either.
Item {
    id: root
    width: 600
    height: 400

    property int pageButtonClicks: 0
    property int pageTaps: 0
    property int rowTaps: 0
    property int sheetButtonClicks: 0
    property real spacerHeight: 0

    // The page: a button over the whole page, and a tap handler.
    Item {
        anchors.fill: parent
        TapHandler { onTapped: root.pageTaps++ }
        Button {
            anchors.fill: parent
            text: "Home button"
            onClicked: root.pageButtonClicks++
        }
    }

    Sheet {
        id: sheet
        cardWidth: 420
        Column {
            width: parent.width
            spacing: 16
            Txt {
                objectName: "sheetTitle"
                width: parent.width
                text: "What Notifications shows"
                role: "headline"
            }
            // A row picked with a tap, as the sheet's check boxes are.
            Item {
                objectName: "tapRow"
                width: parent.width
                height: 44
                TapHandler { onTapped: root.rowTaps++ }
            }
            Item {
                width: parent.width
                height: root.spacerHeight
                visible: root.spacerHeight > 0
            }
            Button {
                objectName: "sheetButton"
                anchors.right: parent.right
                text: "Done"
                onClicked: root.sheetButtonClicks++
            }
        }
    }

    TestCase {
        name: "SheetClickThrough"
        when: windowShown

        function init() {
            root.pageButtonClicks = 0
            root.pageTaps = 0
            root.rowTaps = 0
            root.sheetButtonClicks = 0
            root.spacerHeight = 0
            sheet.open()
            waitForRendering(sheet, 500)
        }

        function cleanup() {
            sheet.close()
            root.spacerHeight = 0
            const flick = findChild(sheet, "sheetFlick")
            if (flick) flick.contentY = 0
        }

        function pageUntouched(where) {
            compare(root.pageButtonClicks, 0, "the page's button stays unclicked (" + where + ")")
            compare(root.pageTaps, 0, "the page's tap handler stays untapped (" + where + ")")
        }

        function test_a_row_tap_stays_in_the_sheet() {
            const row = findChild(sheet, "tapRow")
            verify(row !== null)
            mouseClick(row)
            compare(root.rowTaps, 1, "the row takes the tap")
            pageUntouched("row")
            verify(sheet.opened)
        }

        function test_a_button_click_stays_in_the_sheet() {
            const button = findChild(sheet, "sheetButton")
            verify(button !== null)
            mouseClick(button)
            compare(root.sheetButtonClicks, 1, "the sheet's button takes the click")
            pageUntouched("button")
        }

        function test_a_click_on_the_card_stays_in_the_sheet() {
            const title = findChild(sheet, "sheetTitle")
            verify(title !== null)
            mouseClick(title)
            pageUntouched("card")
            verify(sheet.opened, "a click on the card keeps it open")
            mouseClick(title, 4, 4, Qt.RightButton)
            pageUntouched("right click on the card")
        }

        function test_a_click_on_the_scrim_only_closes_the_sheet() {
            mouseClick(root, 8, 8)
            verify(!sheet.opened, "a click outside closes the sheet")
            pageUntouched("scrim")
        }

        function test_a_tall_sheet_still_scrolls_by_dragging() {
            root.spacerHeight = 600
            waitForRendering(sheet, 500)
            const flick = findChild(sheet, "sheetFlick")
            verify(flick !== null && flick.interactive, "the tall sheet scrolls")
            const title = findChild(sheet, "sheetTitle")
            const from = title.mapToItem(root, title.width / 2, title.height / 2)
            mousePress(root, from.x, from.y + 120)
            for (let i = 1; i <= 10; i++)
                mouseMove(root, from.x, from.y + 120 - i * 15)
            mouseRelease(root, from.x, from.y + 120 - 150)
            tryVerify(() => flick.contentY > 50, 2000, "a drag scrolls it: " + flick.contentY)
            pageUntouched("drag")
            verify(sheet.opened)
        }

        function test_a_closed_sheet_lets_the_page_be_clicked() {
            sheet.close()
            tryVerify(() => !sheet.visible)
            mouseClick(root, 8, 8)
            compare(root.pageButtonClicks, 1, "the page works once the sheet is gone")
        }
    }
}
