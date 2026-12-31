// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Modal sheets keep outer bleed inside their Flickable clip so a primary
// button's Hive halo (4 px), Graphite shadow (3 px) or keyboard focus ring
// (3 px) along the right or bottom edge isn't sliced off, while preserving
// the 24 px visual padding inside the card.
Item {
    id: root
    width: 600
    height: 400

    property real spacerHeight: 0
    Button { id: launcher; text: "Open" }
    Loader {
        id: palette
        anchors.fill: parent
        active: false
        sourceComponent: CommandPalette {}
    }
    Window {
        id: other
        transientParent: null
        width: 500
        height: 300
        Sheet { id: backgroundSheet; Button { id: backgroundButton; text: "Next" } }
        Sheet { id: prompt; Button { id: confirmPrompt; text: "Confirm" } }
    }
    // As the main window is: a page's sheets open over all of it.
    Window {
        id: hostWindow
        readonly property Item sheetHost: contentItem
        width: 500
        height: 300
        Item {
            id: hostedPage
            x: 100
            width: 400
            height: 300
            Sheet {
                id: hosted
                Txt { role: "headline"; text: "Rename the page" }
                footer: Button { id: footerButton; text: "Save"; anchors.right: parent.right; anchors.verticalCenter: parent.verticalCenter }
            }
        }
    }
    // The one empty state every page uses.
    EmptyState {
        id: empty
        parent: root
        z: -1
        iconPath: Icons.photo
        title: "No photos"
        body: "Nothing here yet."
        onAction: root.actions++
    }
    property int actions: 0
    Component {
        id: question
        Sheet {
            id: asked
            property int deleted: 0
            property int dismissals: 0
            onDismissed: dismissals++
            Button { objectName: "deleteIt"; text: "Delete"; onClicked: asked.deleted++ }
        }
    }
    // The column every page's content stands in.
    Item {
        id: wide
        width: 1400
        height: 10
        PageColumn { id: pageColumn }
    }
    Sheet {
        id: nested
        Button { id: nestedButton; text: "Back" }
    }

    Sheet {
        id: sheet
        cardWidth: 420
        Column {
            width: parent.width
            spacing: 16
            Txt {
                width: parent.width
                text: "Allow Phone to control this PC?"
                role: "headline"
            }
            Item {
                width: parent.width
                height: root.spacerHeight
                visible: root.spacerHeight > 0
            }
            Row {
                anchors.right: parent.right
                spacing: 10
                Button {
                    id: notNow
                    variant: "text"
                    text: "Not now"
                }
                Button {
                    id: allowButton
                    objectName: "allowButton"
                    text: "Allow"
                }
            }
        }
    }

    TestCase {
        name: "Sheet"
        when: windowShown

        function init() {
            Preferences.theme = "hive"
            root.spacerHeight = 0
            sheet.close()
            const flick = findChild(sheet, "sheetFlick")
            if (flick) flick.contentY = 0
        }

        function cleanup() {
            palette.active = false
            prompt.close()
            backgroundSheet.close()
            other.hide()
            root.Window.window.requestActivate()
            nested.close()
            nested.dismissable = true
            sheet.close()
            root.spacerHeight = 0
            Preferences.theme = "bloom"
        }

        function test_prompt_in_inactive_window() {
            other.show()
            other.requestActivate()
            tryCompare(other, "active", true)
            backgroundSheet.open()
            backgroundButton.forceActiveFocus()
            root.Window.window.requestActivate()
            tryCompare(other, "active", false)
            sheet.open()
            prompt.open()
            verify(prompt.topmost && !backgroundSheet.topmost && sheet.topmost)
            other.requestActivate()
            tryCompare(other, "active", true)
            backgroundButton.forceActiveFocus()
            verify(prompt.inside(other.activeFocusItem))
            prompt.close()
            tryCompare(backgroundButton, "activeFocus", true)
        }

        // The rail and the title bar dim too, and every sheet is in the middle.
        function test_a_pages_sheet_covers_the_window_and_hides_with_its_page() {
            hostWindow.show()
            // The window has its size once it's up.
            tryCompare(hostWindow.contentItem, "width", 500)
            hosted.open()
            compare(hosted.parent, hostWindow.contentItem)
            compare(hosted.width, 500)
            compare(hosted.Accessible.name, "Rename the page")
            verify(hosted.visible)
            hostedPage.visible = false
            verify(!hosted.visible, "another page shows: its sheet goes with it")
            hostedPage.visible = true
            verify(hosted.visible, "and is back with the page")
            const card = findChild(hosted, "sheetCard")
            const at = footerButton.mapToItem(card, 0, footerButton.height)
            verify(at.y <= card.height && at.y > card.height - 72, "its footer stays in the card")
            hosted.close()
            tryVerify(() => !hosted.visible, 2000)
            hostWindow.hide()
        }

        function test_an_empty_state_offers_one_thing_to_do() {
            const reconnect = findChild(empty, "emptyReconnect")
            const action = findChild(empty, "emptyAction")
            verify(!reconnect.visible && !action.visible)
            empty.actionText = "Try again"
            verify(action.visible)
            action.clicked()
            compare(root.actions, 1)
            const calls = AppController.syncNowCalls
            empty.offline = true
            verify(reconnect.visible && !action.visible)
            reconnect.clicked()
            compare(AppController.syncNowCalls, calls + 1)
            empty.offline = false
            empty.actionText = ""
            const content = findChild(empty, "emptyStateContent")
            verify(content.y < (empty.height - content.height) / 2, "a little above the middle")
        }

        function test_every_page_starts_at_the_same_edge() {
            compare(pageColumn.x, Theme.contentPadding)
            compare(pageColumn.width, 1040)
            wide.width = 700
            compare(pageColumn.width, 700 - Theme.contentPadding * 2)
            wide.width = 1400
            wide.LayoutMirroring.enabled = true
            wide.LayoutMirroring.childrenInherit = true
            compare(pageColumn.x + pageColumn.width, 1400 - Theme.contentPadding)
            wide.LayoutMirroring.enabled = false
        }

        function test_it_comes_up_as_one_picture_and_goes_back_down() {
            Appearance.reduceMotion = false
            tryVerify(() => !sheet.visible, 2000)
            sheet.open()
            const card = findChild(sheet, "sheetCard")
            const drawn = () => card.mapToItem(root, 0, 0).y
            const from = drawn()
            verify(sheet.moving && sheet.topmost, "it has the keyboard from the start")
            tryVerify(() => !sheet.moving, 2000)
            const place = drawn()
            compare(from, place + Theme.pageTravel)
            sheet.close()
            verify(sheet.visible && !sheet.topmost)
            tryVerify(() => drawn() > place, 1000)
            sheet.open()
            verify(drawn() < place + Theme.leaveTravel, "opened again it turns round from there")
            tryVerify(() => !sheet.moving && drawn() === place, 2000)
            sheet.close()
            tryVerify(() => !sheet.visible, 2000)
            Appearance.reduceMotion = true
        }

        // More comes into it: its edges move there, and what's in it goes
        // with the upper one from where it was.
        function test_it_grows_and_shrinks_from_where_its_edges_were() {
            Appearance.reduceMotion = false
            sheet.open()
            const card = findChild(sheet, "sheetCard")
            tryVerify(() => !sheet.moving, 2000)
            wait(130)
            const top = () => card.mapToItem(root, 0, 0).y
            const bottom = () => card.mapToItem(root, 0, card.height).y
            const was = [top(), bottom()]
            root.spacerHeight = 60
            tryVerify(() => sheet.moving, 1000)
            verify(top() > was[0] - 20 && bottom() < was[1] + 20, "on its way: " + top() + " " + bottom())
            tryVerify(() => !sheet.moving, 2000)
            const grown = [top(), bottom()]
            compare(Math.round(grown[1] - grown[0]), Math.round(was[1] - was[0]) + 76)
            root.spacerHeight = 0
            tryVerify(() => sheet.moving, 1000)
            verify(bottom() > was[1] + 5, "and back")
            const picture = card.parent.parent.parent
            verify(picture.height >= card.height - 0.01, "nothing of it is cut off meanwhile")
            tryVerify(() => !sheet.moving, 2000)
            compare([top(), bottom()], was)
            Appearance.reduceMotion = true
            root.spacerHeight = 60
            tryCompare(card, "height", grown[1] - grown[0], 500)
            verify(!sheet.moving, "at once with reduced motion")
        }

        // Escape, and at once a click, Enter, or scrim tap on what's still seen.
        function test_a_dialog_that_closes_does_nothing_more_data() {
            return [{ tag: "click" }, { tag: "enter" }, { tag: "scrim" }]
        }
        function test_a_dialog_that_closes_does_nothing_more(data) {
            Appearance.reduceMotion = false
            const asks = createTemporaryObject(question, root)
            asks.open()
            tryCompare(asks, "moving", false, 2000)
            const button = findChild(asks, "deleteIt")
            button.forceActiveFocus(Qt.TabFocusReason)
            asks.close()
            wait(30)
            verify(asks.visible)
            if (data.tag === "click")
                mouseClick(button)
            else if (data.tag === "enter")
                keyClick(Qt.Key_Return)
            else
                mouseClick(asks, 8, 8)
            compare(asks.deleted, 0)
            compare(asks.dismissals, 0)
            verify(button.enabled, "nor does it turn grey")
            tryCompare(asks, "visible", false, 2000)
            Appearance.reduceMotion = true
        }

        function test_palette_over_sheet() {
            sheet.open()
            allowButton.forceActiveFocus()
            palette.active = true
            const input = findChild(palette.item, "commandSearch")
            tryCompare(input, "activeFocus", true)
            verify(!sheet.topmost)
            keyClick(Qt.Key_A)
            compare(input.text, "a")
            const closes = AppController.closeCommandPaletteCalls
            keyClick(Qt.Key_Escape)
            compare(AppController.closeCommandPaletteCalls, closes + 1)
            verify(sheet.opened)
            palette.active = false
            tryCompare(allowButton, "activeFocus", true)
        }

        function test_a_sheet_opening_over_the_palette_closes_it() {
            palette.active = true
            const input = findChild(palette.item, "commandSearch")
            tryCompare(input, "activeFocus", true)
            const closes = AppController.closeCommandPaletteCalls
            // A phone's prompt opens while the palette is up: the palette is
            // asked to close, so the prompt doesn't take the keyboard unseen.
            sheet.open()
            compare(AppController.closeCommandPaletteCalls, closes + 1)
            palette.active = false
            tryVerify(() => sheet.inside(root.Window.window.activeFocusItem))
            sheet.close()
        }

        function test_close_parent_before_nested_sheet() {
            launcher.forceActiveFocus()
            sheet.open()
            allowButton.forceActiveFocus()
            nested.open()
            sheet.close()
            verify(nested.topmost)
            nested.close()
            verify(launcher.activeFocus)
        }

        function test_focus_wrap_and_nested_escape() {
            launcher.forceActiveFocus()
            sheet.open()
            compare(sheet.Accessible.role, Accessible.Dialog)
            allowButton.forceActiveFocus()
            keyClick(Qt.Key_Tab)
            verify(notNow.activeFocus)
            keyClick(Qt.Key_Backtab)
            verify(allowButton.activeFocus)
            nested.dismissable = false
            nested.open()
            nestedButton.forceActiveFocus()
            keyClick(Qt.Key_Escape)
            verify(sheet.opened && nested.opened)
            keyClick(Qt.Key_Tab)
            verify(nestedButton.activeFocus)
            nested.dismissable = true
            keyClick(Qt.Key_Escape)
            verify(sheet.opened && !nested.opened)
            verify(allowButton.activeFocus)
            keyClick(Qt.Key_Escape)
            verify(launcher.activeFocus)
        }

        function test_bottom_right_button_keeps_room_for_halo_and_shadow() {
            sheet.open()
            waitForRendering(sheet, 500)

            const card = findChild(sheet, "sheetCard")
            const flick = findChild(sheet, "sheetFlick")
            const body = findChild(sheet, "sheetBody")
            const allow = findChild(sheet, "allowButton")
            verify(card !== null && flick !== null && body !== null && allow !== null)

            // Visual 24 px padding and card sizing stay unchanged.
            const bodyInCard = body.mapToItem(card, 0, 0)
            compare(bodyInCard.x, 24)
            compare(bodyInCard.y, 24)
            compare(body.width, card.width - 48)
            compare(card.height, body.childrenRect.height + 48)
            verify(!flick.interactive, "short sheet does not scroll")

            // At least 4 px of unclipped bleed on all four sides (covers Hive's
            // 4 px halo, Graphite's 3 px shadow, and the 3 px focus ring).
            const bodyTL = body.mapToItem(flick, 0, 0)
            verify(bodyTL.x >= 4, "left bleed room inside clip: " + bodyTL.x)
            verify(bodyTL.y >= 4, "top bleed room inside clip: " + bodyTL.y)

            const allowBR = allow.mapToItem(flick, allow.width, allow.height)
            verify(flick.width - allowBR.x >= 4, "right halo not clipped: " + (flick.width - allowBR.x))
            verify(flick.height - allowBR.y >= 4, "bottom halo not clipped: " + (flick.height - allowBR.y))
        }

        function test_tall_sheet_scrolls_and_keeps_bleed_at_top_and_bottom() {
            root.spacerHeight = 500
            sheet.open()
            waitForRendering(sheet, 500)

            const card = findChild(sheet, "sheetCard")
            const flick = findChild(sheet, "sheetFlick")
            const body = findChild(sheet, "sheetBody")
            const allow = findChild(sheet, "allowButton")
            verify(card !== null && flick !== null && body !== null && allow !== null)

            compare(card.height, root.height - 48)
            verify(flick.interactive, "tall sheet scrolls")
            compare(body.mapToItem(card, 0, 0).y, 24)
            verify(body.mapToItem(flick, 0, 0).y >= 4, "top bleed at scroll start")

            flick.contentY = flick.contentHeight - flick.height
            waitForRendering(sheet, 500)

            const allowCardBottom = card.height - allow.mapToItem(card, 0, allow.height).y
            verify(Math.abs(allowCardBottom - 24) < 1, "24 px bottom padding at scroll end: " + allowCardBottom)
            const allowBR = allow.mapToItem(flick, allow.width, allow.height)
            verify(flick.width - allowBR.x >= 4, "right halo not clipped in tall sheet")
            verify(flick.height - allowBR.y >= 4, "bottom halo not clipped at scroll end")
        }
    }
}
