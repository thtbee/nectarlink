// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Home you can arrange (#476), free-form: the cards sit on a 12-column grid
// in order, each under the lowest card in its columns; a narrow window widens
// cards to their minimum and a very narrow one shows one column. Cards drag
// anywhere and snap, their edges resize them in column and size steps, the
// "…" menu and the keys do the same through Preferences (one undo step
// each), a picked-up card moves with the arrows and Escape puts it back,
// hiding offers Undo, and Add cards and Choose what it shows work without
// dragging. Now playing sits inside the phone card (beside the details, or
// under them when the card is narrow) unless the phone card is Small.
// Outside Customize, columns no card uses close up (#1622).
Item {
    id: root
    width: 1000
    height: 1000

    property bool nothingPlays: false
    property real gridWidth: 960

    HomeLayoutController {
        id: ctl
        deviceId: "phone1"
        deviceName: "Pixel 9"
    }
    NowPlayingSelection {
        id: pick
        phoneDevice: "phone1"
    }

    Column {
        width: 960
        spacing: 16

        HomeEditBar {
            id: bar
            width: parent.width
            visible: ctl.editing
            controller: ctl
            otherPhones: ["phone2"]
        }

        HomeGrid {
            id: grid
            width: root.gridWidth
            height: implicitHeight
            controller: ctl
            // Cards jump to their places, so positions read right away.
            allowMotion: false

            HomeCardFrame {
                id: deviceCard
                cardId: "device"
                controller: ctl
                hero: true
                // As on Home: Medium and Large show the details with the
                // player; Small is one row.
                HomeDeviceLayout {
                    id: deviceBody
                    width: parent.width
                    visible: deviceCard.size !== "s"
                    lineUpWith: phoneInfo
                    player: HomePlayerPanel {
                        id: devicePlayer
                        width: parent.width
                        media: pick
                        active: ctl.playerInDevice
                    }
                    Rectangle { id: phoneInfo; width: parent.width; height: 120; color: "transparent" }
                }
                Rectangle { width: parent.width; height: 44; visible: deviceCard.size === "s"; color: "transparent" }
            }
            HomeCardFrame {
                id: chatCard
                cardId: "chat"
                controller: ctl
                Rectangle { width: parent.width; height: 60; color: "transparent" }
            }
            HomeCardFrame {
                id: playerCard
                cardId: "nowPlaying"
                controller: ctl
                idle: root.nothingPlays
                restingNote: "Shows when something plays"
                Rectangle { width: parent.width; height: 80; color: "transparent" }
            }
            HomeCardFrame {
                id: quickCard
                cardId: "quickActions"
                controller: ctl
                Rectangle { width: parent.width; height: 90; color: "transparent" }
            }
            HomeCardFrame {
                id: typeCard
                cardId: "typeOnPhone"
                controller: ctl
                Rectangle { width: parent.width; height: 40; color: "transparent" }
            }
            HomeCardFrame {
                id: feedCard
                cardId: "notifications"
                controller: ctl
                Rectangle { width: parent.width; height: 200; color: "transparent" }
            }
        }
    }

    HomeGallerySheet {
        id: gallery
    }
    HomeChooseSheet {
        id: chooser
    }

    SignalSpy { id: toastSpy; target: ctl; signalName: "toast" }
    SignalSpy { id: menuSpy; target: ctl; signalName: "menuRequested" }
    SignalSpy { id: chooseSpy; target: ctl; signalName: "chooseRequested" }

    TestCase {
        name: "HomeLayout"
        when: windowShown

        function lastOp() {
            return Preferences.homeOps.length > 0 ? Preferences.homeOps[Preferences.homeOps.length - 1] : null
        }
        function ids() {
            return ctl.layout.cards.map(c => c.id)
        }
        function keys(cardId) {
            return ctl.menuEntries(cardId).filter(e => !e.separator).map(e => e.key)
        }
        function entry(cardId, key) {
            return ctl.menuEntries(cardId).find(e => e.key === key)
        }
        // Lets the window lay out and draw what changed (columns, rows and
        // the cards put back in reading order) before a click aims at it.
        function settle() {
            waitForRendering(root, 500)
            wait(30)
        }

        // The order the grid keeps its cards in: reading order, then the rest.
        function stackOrder() {
            const shown = grid.readingOrder
            return shown.concat(ids().filter(id => shown.indexOf(id) < 0)).join(",")
        }
        // A point in a card, in the window's terms (cards move while dragged).
        function at(item, x, y) {
            return item.mapToItem(root, x, y)
        }
        // Presses at `from` (an item's point), moves by (dx, dy) in two steps
        // past the drag threshold, and (unless `hold`) lets go.
        function drag(item, x, y, dx, dy, hold) {
            const p = at(item, x, y)
            mousePress(root, p.x, p.y)
            mouseMove(root, p.x + dx / 2 + (dx === 0 ? 8 : 0), p.y + dy / 2, -1, Qt.LeftButton)
            mouseMove(root, p.x + dx, p.y + dy, -1, Qt.LeftButton)
            if (!hold)
                mouseRelease(root, p.x + dx, p.y + dy)
            return Qt.point(p.x + dx, p.y + dy)
        }
        // Where a card's body is: below its header and edit row, clear of its edges.
        function bodyPoint(card) {
            return Qt.point(card.width / 2, card.height - 40)
        }
        function span(id) {
            const c = ctl.card(id)
            return [c.x, c.w].join()
        }

        function init() {
            gallery.close()
            chooser.close()
            ctl.cancelPick()
            if (ctl.editing)
                ctl.finishEditing()
            root.nothingPlays = false
            root.gridWidth = 960
            MediaList.clear()
            MediaList.revision = 0
            Preferences.mediaLayout = "compact"
            Preferences.resetHomeStub()
            // A sheet a test left open fades out: let it go before the next
            // test aims at the cards under it.
            tryVerify(() => !gallery.visible && !chooser.visible, 2000)
            toastSpy.clear()
            menuSpy.clear()
            chooseSpy.clear()
            settle()
            grid.restack()
            compare(grid.order, stackOrder())
        }

        function test_every_card_shows_its_title() {
            for (const card of [chatCard, quickCard, typeCard, feedCard]) {
                const title = findChild(card, "cardTitle")
                verify(title !== null)
                verify(title.text.length > 0, card.cardId + " has a title")
                verify(title.width > 0, card.cardId + "'s title takes room")
                verify(title.width >= Math.min(title.implicitWidth, 40), card.cardId + "'s title isn't squeezed to nothing")
            }
        }

        function test_buttons_that_dont_fit_go_under_the_title() {
            const header = findChild(feedCard, "cardHeader")
            const actions = findChild(feedCard, "cardActions")
            const title = findChild(feedCard, "cardTitle")
            verify(!header.stacked, "no buttons, one line")
            const small = Qt.createQmlObject('import QtQuick; Rectangle { width: 60; height: 28 }', actions)
            settle()
            verify(!header.stacked, "a button that fits stays beside the title")
            compare(actions.y, Math.round((header.lineHeight - actions.height) / 2))
            verify(actions.x >= title.x + title.width, "beside, not over the title")
            const wide = Qt.createQmlObject('import QtQuick; Rectangle { width: 900; height: 28 }', actions)
            settle()
            verify(header.stacked, "too wide: a line of their own")
            verify(actions.y >= header.lineHeight, "under the title")
            verify(actions.x >= 0, "inside the card")
            verify(actions.width <= header.width, "not past the card's edge")
            verify(title.width > 0, "the title still shows")
            verify(header.height > header.lineHeight, "the header makes room")
            wide.destroy()
            small.destroy()
            settle()
            verify(!header.stacked)
            compare(header.height, header.lineHeight)
        }

        function test_cards_sit_on_the_grid_in_order() {
            verify(!grid.stacked)
            compare(grid.minSpan, 4, "240 px is 4 of 12 columns at 960 px")
            // The default: 7 + 5 columns, as the two columns were.
            compare(deviceCard.x, 0)
            compare(chatCard.y, 0)
            compare(chatCard.x, deviceCard.width + grid.gutter, "one gutter between them")
            compare(chatCard.x + chatCard.width, grid.width, "flush with the grid's edge")
            compare(chatCard.x, grid.edge(7))
            // Each card sits under the lowest card in its columns, a gutter
            // below. Now playing is inside the phone card, so Quick actions is next.
            compare(quickCard.y, deviceCard.y + deviceCard.height + grid.gutter)
            compare(typeCard.y, chatCard.y + chatCard.height + grid.gutter)
            compare(grid.implicitHeight, feedCard.y + feedCard.height)
            // Tab and screen readers read top to bottom, then left to right.
            compare(grid.readingOrder.slice(0, 2).join(), "device,chat")
            tryCompare(grid, "order", stackOrder())
            compare(grid.frames.map(f => f.cardId).join(), stackOrder())
            verify(ctl.accessibleName("chat").indexOf("columns 8 to 12") >= 0)
        }

        function test_a_card_sits_under_the_lowest_card_in_its_columns() {
            verify(ctl.place("chat", { index: 1, x: 0, w: 12 }))
            compare(chatCard.width, grid.width)
            compare(chatCard.y, deviceCard.y + deviceCard.height + grid.gutter)
            // Both sides of the full-width card go under it.
            compare(quickCard.y, chatCard.y + chatCard.height + grid.gutter)
            compare(typeCard.y, chatCard.y + chatCard.height + grid.gutter)
            verify(ctl.accessibleName("chat").indexOf("full width") >= 0)
        }

        function test_the_default_stays_two_columns_down_to_one_column() {
            root.gridWidth = 620
            verify(!grid.stacked)
            compare(grid.minSpan, 5)
            compare(chatCard.y, 0, "7 + 5 columns still fit side by side")
            compare(chatCard.x + chatCard.width, grid.width)
            root.gridWidth = 600
            verify(grid.stacked)
            verify(ctl.stacked)
            // One column: every card full width, in order.
            for (const card of [deviceCard, chatCard, quickCard, typeCard, feedCard]) {
                compare(card.x, 0)
                compare(card.width, 600)
            }
            compare(chatCard.y, deviceCard.y + deviceCard.height + grid.gutter)
            compare(quickCard.y, chatCard.y + chatCard.height + grid.gutter)
            compare(span("chat"), "7,5", "the saved columns stay for a wider window")
            root.gridWidth = 960
            compare(chatCard.y, 0)
        }

        function test_a_narrow_window_widens_a_card_to_its_minimum() {
            verify(ctl.place("chat", { index: 1, x: 10, w: 2 }))
            // 4 columns at 960 px, moved in to fit.
            compare(chatCard.x, grid.edge(8))
            compare(chatCard.x + chatCard.width, grid.width)
            verify(chatCard.width >= 240)
            root.gridWidth = 700
            compare(grid.minSpan, 5)
            compare(chatCard.x, grid.edge(7))
            compare(chatCard.x + chatCard.width, 700)
            verify(chatCard.width >= 240)
            compare(chatCard.y, 0, "still beside the phone")
            compare(span("chat"), "10,2", "the saved span isn't changed")
        }

        function test_the_page_previews_a_place_as_rust_saves_it() {
            const l = ctl.layout
            const t = { index: 3, x: 9, w: 6, size: "l" }
            const mine = ctl.withPlace(l, "chat", t)
            const saved = JSON.parse(Preferences.previewHomeLayout(JSON.stringify(l),
                JSON.stringify({ op: "place", card: "chat", index: 3, x: 9, w: 6, size: "l" })))
            compare(JSON.stringify(mine.cards), JSON.stringify(saved.cards))
            compare(mine.cards[3].x, 6, "kept inside the grid")
        }

        function test_drag_moves_a_card_where_it_is_dropped() {
            ctl.startEditing()
            settle()
            const p = bodyPoint(chatCard)
            const end = drag(chatCard, p.x, p.y, -chatCard.x, -chatCard.y, true)
            verify(ctl.holding)
            compare(grid.heldId, "chat")
            verify(findChild(grid, "homeDropSlot").visible)
            compare(Preferences.homeOps.length, 0, "nothing is saved while it's held")
            verify(deviceCard.y > 0, "the others make room")
            mouseRelease(root, end.x, end.y)
            verify(!ctl.holding)
            compare(Preferences.homeOps.length, 1, "one drop is one undo step")
            compare(lastOp().op, "place")
            compare(ids()[0], "chat")
            compare(span("chat"), "0,5")
            compare(chatCard.x, 0)
            compare(chatCard.y, 0)
            compare(deviceCard.y, chatCard.height + grid.gutter, "the phone goes under it")
            verify(Preferences.homeCanUndo)
            tryCompare(grid, "order", stackOrder())
        }

        function test_drag_snaps_to_the_nearest_column() {
            ctl.startEditing()
            settle()
            const p = bodyPoint(typeCard)
            // Half a column and a bit to the left: one column over.
            drag(typeCard, p.x, p.y, -grid.step * 0.6, 0)
            compare(span("typeOnPhone"), "6,5")
            compare(typeCard.x, grid.edge(6))
        }

        function test_hovering_after_a_click_doesnt_lift_a_card() {
            ctl.startEditing()
            settle()
            const p = at(chatCard, chatCard.width / 2, chatCard.height - 40)
            mouseClick(root, p.x, p.y)
            mouseMove(root, p.x - 60, p.y)
            mouseMove(root, p.x - 120, p.y + 10)
            compare(grid.heldId, "", "no button, no drag")
            verify(!ctl.holding)
            compare(Preferences.homeOps.length, 0)
        }

        function test_dropping_where_it_started_changes_nothing() {
            ctl.startEditing()
            settle()
            const p = bodyPoint(chatCard)
            const start = at(chatCard, p.x, p.y)
            mousePress(root, start.x, start.y)
            mouseMove(root, start.x + 20, start.y + 10, -1, Qt.LeftButton)
            verify(ctl.holding)
            mouseMove(root, start.x + 2, start.y, -1, Qt.LeftButton)
            mouseRelease(root, start.x + 2, start.y)
            compare(Preferences.homeOps.length, 0)
            compare(span("chat"), "7,5")
        }

        function test_escape_puts_a_dragged_card_back() {
            ctl.startEditing()
            settle()
            const p = bodyPoint(chatCard)
            const end = drag(chatCard, p.x, p.y, -300, 0, true)
            verify(ctl.holding)
            keyClick(Qt.Key_Escape)
            verify(!ctl.holding)
            compare(ctl.preview, null)
            mouseRelease(root, end.x, end.y)
            compare(Preferences.homeOps.length, 0)
            compare(chatCard.x, grid.edge(7))
            verify(ctl.editing, "Escape put the card back, it didn't end customizing")
        }

        function test_the_right_edge_resizes_in_column_steps() {
            ctl.startEditing()
            settle()
            const handle = findChild(deviceCard, "resizeRight")
            verify(handle.visible)
            const p = at(handle, 6, 10)
            mousePress(root, p.x, p.y)
            mouseMove(root, p.x + 100, p.y, -1, Qt.LeftButton)
            compare(ctl.card("device").w, 8, "100 px is one column")
            compare(deviceCard.width, grid.spanPx(0, 8).w)
            verify(findChild(grid, "homeResizeBadge").visible)
            verify(grid.heldText.indexOf("8 column") >= 0)
            mouseMove(root, p.x + 170, p.y, -1, Qt.LeftButton)
            compare(ctl.card("device").w, 9)
            mouseRelease(root, p.x + 170, p.y)
            compare(Preferences.homeOps.length, 1)
            compare(lastOp().op, "place")
            compare(span("device"), "0,9")
            // The phone now reaches into the right side: what was there goes under it.
            compare(chatCard.y, deviceCard.y + deviceCard.height + grid.gutter)
        }

        function test_resizing_stops_at_the_grid_and_the_minimum() {
            ctl.startEditing()
            settle()
            const handle = findChild(deviceCard, "resizeRight")
            const p = at(handle, 6, 10)
            mousePress(root, p.x, p.y)
            mouseMove(root, p.x + 2000, p.y, -1, Qt.LeftButton)
            compare(ctl.card("device").w, 12)
            mouseMove(root, p.x - 2000, p.y, -1, Qt.LeftButton)
            compare(ctl.card("device").w, grid.minSpan)
            mouseRelease(root, p.x - 2000, p.y)
            compare(span("device"), "0,4")
        }

        function test_the_left_edge_keeps_the_right_edge_where_it_is() {
            ctl.startEditing()
            settle()
            const handle = findChild(chatCard, "resizeLeft")
            const p = at(handle, 6, 10)
            mousePress(root, p.x, p.y)
            mouseMove(root, p.x - 170, p.y, -1, Qt.LeftButton)
            mouseRelease(root, p.x - 170, p.y)
            compare(span("chat"), "5,7")
            compare(chatCard.x + chatCard.width, grid.width)
        }

        function test_the_bottom_edge_steps_the_size() {
            ctl.startEditing()
            settle()
            const handle = findChild(chatCard, "resizeBottom")
            verify(handle.visible)
            const p = at(handle, handle.width / 2, 6)
            mousePress(root, p.x, p.y)
            mouseMove(root, p.x, p.y + 50, -1, Qt.LeftButton)
            compare(ctl.card("chat").size, "l")
            mouseMove(root, p.x, p.y - 50, -1, Qt.LeftButton)
            compare(ctl.card("chat").size, "s")
            mouseRelease(root, p.x, p.y - 50)
            compare(Preferences.homeOps.length, 1)
            compare(lastOp().size, "s")
            compare(ctl.card("chat").size, "s")
            compare(span("chat"), "7,5", "the bottom edge leaves the columns alone")
        }

        function test_escape_puts_a_resize_back() {
            ctl.startEditing()
            settle()
            const handle = findChild(deviceCard, "resizeCorner")
            verify(handle.visible)
            const p = at(handle, 12, 12)
            mousePress(root, p.x, p.y)
            mouseMove(root, p.x + 170, p.y + 50, -1, Qt.LeftButton)
            compare(ctl.card("device").w, 9)
            compare(ctl.card("device").size, "l")
            keyClick(Qt.Key_Escape)
            mouseRelease(root, p.x + 170, p.y + 50)
            compare(Preferences.homeOps.length, 0)
            compare(span("device"), "0,7")
            compare(ctl.card("device").size, "m")
        }

        function test_handles_show_only_while_customizing() {
            const right = findChild(chatCard, "resizeRight")
            const bottom = findChild(chatCard, "resizeBottom")
            verify(!right.visible)
            ctl.startEditing()
            settle()
            verify(right.visible)
            verify(bottom.visible)
            verify(!findChild(chatCard, "cardWide"), "no Wide chip: a card is as wide as its columns")
            root.gridWidth = 600
            verify(!right.visible, "one column: no sides to drag")
            verify(bottom.visible, "the size still steps")
        }

        function test_the_menu_offers_only_what_the_card_can_do() {
            compare(keys("chat").join(), "up,down,left,right,wider,narrower,size:s,size:m,size:l,hide,customize")
            verify(!entry("chat", "up").enabled, "nothing above it in its columns")
            verify(entry("chat", "down").enabled)
            verify(entry("chat", "left").enabled)
            verify(!entry("chat", "right").enabled, "at the grid's edge")
            verify(entry("chat", "wider").enabled)
            verify(entry("chat", "narrower").enabled)
            verify(entry("chat", "size:m").checked)
            verify(!entry("chat", "size:l").checked)
            verify(keys("notifications").indexOf("wide") < 0, "wide is just every column now")
            compare(keys("nowPlaying").length, 0, "inside the phone card, Now playing has no menu of its own")
            verify(keys("quickActions").indexOf("choose") >= 0)
            verify(keys("device").indexOf("hide") < 0, "the phone card can't be hidden")
            compare(keys("typeOnPhone").filter(k => k.startsWith("size:")).join(), "size:s,size:m")
            ctl.startEditing()
            verify(keys("chat").indexOf("customize") < 0, "already customizing")
            root.gridWidth = 600
            compare(keys("chat").join(), "up,down,size:s,size:m,size:l,hide", "one column: no sides")
        }

        function test_menu_actions_change_the_layout() {
            ctl.runMenu("chat", "size:l")
            compare(lastOp().op, "setSize")
            compare(lastOp().size, "l")
            compare(ctl.card("chat").size, "l")

            ctl.runMenu("chat", "down")
            compare(lastOp().op, "place")
            verify(ids().indexOf("chat") > ids().indexOf("typeOnPhone"))
            tryCompare(grid, "order", stackOrder())

            ctl.runMenu("chat", "left")
            compare(span("chat"), "6,5")
            ctl.runMenu("chat", "wider")
            compare(span("chat"), "6,6")
            ctl.runMenu("chat", "wider")
            compare(span("chat"), "5,7", "at the grid's edge it grows to the left")
            ctl.runMenu("chat", "narrower")
            compare(span("chat"), "5,6")
            compare(Preferences.homeOps.length, 6, "each is one step")

            ctl.setSize("device", "s")
            verify(entry("nowPlaying", "autoHide").checked, "its own card again: its menu is back")
            ctl.runMenu("nowPlaying", "autoHide")
            verify(!ctl.card("nowPlaying").autoHide)
            ctl.runMenu("quickActions", "choose")
            compare(chooseSpy.count, 1)
            compare(chooseSpy.signalArguments[0][0], "quickActions")
        }

        function test_hiding_takes_no_space_and_offers_undo() {
            const typeY = typeCard.y
            ctl.runMenu("chat", "hide")
            verify(!chatCard.visible)
            compare(typeCard.y, 0, "the card under it moves up")
            compare(toastSpy.count, 1)
            compare(toastSpy.signalArguments[0][1], "step")
            ctl.undoToast("step")
            verify(chatCard.visible)
            compare(typeCard.y, typeY)
        }

        function test_undo_and_redo_from_the_edit_bar() {
            ctl.startEditing()
            verify(bar.visible)
            const undo = findChild(bar, "homeUndo")
            const redo = findChild(bar, "homeRedo")
            verify(!undo.enabled)
            ctl.setSize("notifications", "l")
            verify(undo.enabled)
            settle()
            mouseClick(undo)
            compare(ctl.card("notifications").size, "m")
            verify(redo.enabled)
            settle()
            mouseClick(redo)
            compare(ctl.card("notifications").size, "l")
            // Done saves (it already has) and offers to put the whole session back.
            settle()
            mouseClick(findChild(bar, "homeDone"))
            verify(!ctl.editing)
            compare(toastSpy.count, 1)
            compare(toastSpy.signalArguments[0][1], "session")
            ctl.undoToast("session")
            compare(ctl.card("notifications").size, "m")
        }

        function test_use_for_all_phones_names_the_others() {
            ctl.startEditing()
            const button = findChild(bar, "homeUseForAll")
            verify(button.visible)
            settle()
            mouseClick(button)
            compare(Preferences.homeUsedForAll.device, "phone1")
            compare(Preferences.homeUsedForAll.others.join(), "phone2")
        }

        function test_space_picks_up_arrows_move_space_drops() {
            ctl.startEditing()
            chatCard.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Space)
            compare(ctl.picked, "chat")
            keyClick(Qt.Key_Left)
            compare(span("chat"), "6,5", "the picked-up card shows where it would go")
            compare(chatCard.x, grid.edge(6))
            keyClick(Qt.Key_Right, Qt.ShiftModifier)
            compare(span("chat"), "6,6", "Shift+arrows resize it")
            compare(Preferences.homeOps.length, 0, "nothing is saved until it's dropped")
            keyClick(Qt.Key_Space)
            compare(ctl.picked, "")
            compare(Preferences.homeOps.length, 1)
            compare(lastOp().op, "set")
            compare(span("chat"), "6,6")
            verify(Preferences.homeCanUndo, "one drop is one undo step")
        }

        function test_escape_puts_a_picked_up_card_back() {
            ctl.startEditing()
            chatCard.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Space)
            keyClick(Qt.Key_Left)
            keyClick(Qt.Key_Escape)
            compare(ctl.picked, "")
            compare(span("chat"), "7,5")
            compare(Preferences.homeOps.length, 0)
            verify(ctl.editing, "Escape cancelled the move, not edit mode")
        }

        function test_arrows_move_and_shift_arrows_resize() {
            ctl.startEditing()
            typeCard.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Up)
            compare(lastOp().op, "place")
            compare(ids().indexOf("typeOnPhone"), ids().indexOf("chat") - 1, "past the card above it")
            compare(typeCard.y, 0)
            tryCompare(grid, "order", stackOrder())
            compare(grid.readingOrder[1], "typeOnPhone")
            keyClick(Qt.Key_Left)
            compare(span("typeOnPhone"), "6,5")
            keyClick(Qt.Key_Right, Qt.AltModifier)
            compare(span("typeOnPhone"), "7,5", "Alt+arrows move too")
            keyClick(Qt.Key_Right)
            compare(span("typeOnPhone"), "7,5", "not past the grid's edge")

            deviceCard.forceActiveFocus(Qt.TabFocusReason)
            const before = Preferences.homeOps.length
            keyClick(Qt.Key_Right, Qt.ShiftModifier)
            compare(span("device"), "0,8")
            keyClick(Qt.Key_Left, Qt.ShiftModifier)
            keyClick(Qt.Key_Left, Qt.ShiftModifier)
            keyClick(Qt.Key_Left, Qt.ShiftModifier)
            keyClick(Qt.Key_Left, Qt.ShiftModifier)
            compare(span("device"), "0,4", "never narrower than its minimum")
            keyClick(Qt.Key_Left, Qt.ShiftModifier)
            compare(span("device"), "0,4")
            compare(Preferences.homeOps.length, before + 5, "each step is one undo step")
            keyClick(Qt.Key_Down, Qt.ShiftModifier)
            compare(ctl.card("device").size, "l")
            keyClick(Qt.Key_Up, Qt.ShiftModifier)
            compare(ctl.card("device").size, "m")
        }

        function test_keys_resize_and_hide() {
            ctl.startEditing()
            feedCard.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_BracketRight)
            compare(lastOp().op, "stepSize")
            compare(lastOp().by, 1)
            compare(ctl.card("notifications").size, "l")
            keyClick(Qt.Key_BracketLeft)
            compare(ctl.card("notifications").size, "m")
            keyClick(Qt.Key_Delete)
            compare(lastOp().op, "hide")
            verify(!feedCard.visible)
            compare(toastSpy.count, 1)
        }

        function test_one_column_moves_in_order_only() {
            root.gridWidth = 600
            ctl.startEditing()
            chatCard.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Left)
            keyClick(Qt.Key_Right, Qt.ShiftModifier)
            compare(Preferences.homeOps.length, 0, "no sides in one column")
            keyClick(Qt.Key_Up)
            compare(ids()[0], "chat")
            compare(chatCard.y, 0)
            verify(ctl.accessibleName("chat").indexOf("position 1 of") >= 0)
        }

        function test_tab_goes_card_to_card_in_reading_order() {
            ctl.startEditing()
            deviceCard.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Tab)
            verify(chatCard.activeFocus)
            keyClick(Qt.Key_Tab)
            // Top to bottom: Type on phone, under the shorter Chat, comes
            // before Quick actions under the phone (Now playing is inside it).
            compare(grid.readingOrder.slice(0, 4).join(), "device,chat,typeOnPhone,quickActions")
            verify(typeCard.activeFocus)
            keyClick(Qt.Key_Tab)
            verify(quickCard.activeFocus, "past Now playing, which is inside the phone card")
            keyClick(Qt.Key_Backtab, Qt.ShiftModifier)
            keyClick(Qt.Key_Backtab, Qt.ShiftModifier)
            verify(chatCard.activeFocus)
        }

        function test_the_menu_key_and_the_dots_open_the_card_menu() {
            chatCard.forceActiveFocus()
            keyClick(Qt.Key_Menu)
            compare(menuSpy.count, 1)
            compare(menuSpy.signalArguments[0][0], "chat")
            verify(menuSpy.signalArguments[0][4], "from the keyboard")
            keyClick(Qt.Key_F10, Qt.ShiftModifier)
            compare(menuSpy.count, 2)
            const dots = findChild(chatCard, "cardMenuButton")
            verify(!dots.visible, "the dots only show while arranging")
            ctl.startEditing()
            settle()
            verify(dots.visible)
            mouseClick(dots)
            compare(menuSpy.count, 3)
            verify(!menuSpy.signalArguments[2][4])
        }

        // #1092: the phone card first in a row sits level with the card
        // beside it, at every size: the same top, and what's inside starts
        // the same way down (the phone's picture where the other card's
        // title is, as the phone card has no header).
        function test_the_phone_card_lines_up_with_the_card_beside_it_data() {
            return [{ tag: "s", size: "s" }, { tag: "m", size: "m" }, { tag: "l", size: "l" }]
        }
        function test_the_phone_card_lines_up_with_the_card_beside_it(data) {
            if (data.size !== "m")
                ctl.setSize("device", data.size)
            tryCompare(deviceCard, "size", data.size)
            settle()
            const top = item => item.mapToItem(grid, 0, 0).y
            compare(deviceCard.x, 0)
            verify(chatCard.x > deviceCard.x + deviceCard.width, "side by side")
            compare(deviceCard.y, 0, "first in its column")
            compare(chatCard.y, deviceCard.y, "the same top")
            compare(deviceCard.padding, chatCard.padding, "the same padding")
            const phoneBody = findChild(deviceCard, "cardBody")
            const chatHeader = findChild(chatCard, "cardHeader")
            compare(top(phoneBody), top(chatHeader), "the phone's content starts where the other card's title does")
            compare(top(phoneBody) - top(deviceCard), deviceCard.padding)

            // Arranging, both have a header, and the headers line up.
            ctl.startEditing()
            settle()
            compare(chatCard.y, deviceCard.y)
            compare(top(findChild(deviceCard, "cardHeader")), top(chatHeader))
            compare(top(phoneBody), top(findChild(chatCard, "cardBody")))
            ctl.finishEditing()
            settle()
            compare(chatCard.y, deviceCard.y)
        }

        function test_the_device_card_has_no_header_outside_customize() {
            const header = findChild(deviceCard, "cardHeader")
            verify(!header.visible, "the phone itself is the card's title")
            ctl.startEditing()
            settle()
            verify(header.visible, "arranging names it")
            ctl.finishEditing()
            settle()
            verify(!header.visible)
        }

        function test_buttons_sit_at_the_cards_edge_outside_customize() {
            const header = findChild(feedCard, "cardHeader")
            const actions = findChild(feedCard, "cardActions")
            const b = Qt.createQmlObject('import QtQuick; Rectangle { width: 60; height: 28 }', actions)
            settle()
            compare(actions.x + actions.width, header.width, "flush with the card's edge")
            ctl.startEditing()
            settle()
            verify(!actions.visible, "while arranging, the card shows only its dots")
            verify(findChild(feedCard, "cardMenuButton").visible)
            ctl.finishEditing()
            b.destroy()
            settle()
        }

        function test_now_playing_hides_when_nothing_plays_and_shows_as_a_ghost_while_arranging() {
            ctl.setSize("device", "s")
            root.nothingPlays = true
            verify(!playerCard.visible)
            compare(quickCard.y, deviceCard.y + deviceCard.height + grid.gutter, "it takes no space")
            ctl.startEditing()
            verify(playerCard.visible)
            verify(playerCard.resting)
            ctl.finishEditing()
            ctl.setAutoHide("nowPlaying", false)
            verify(playerCard.visible, "with Hide when nothing plays off, it stays")
        }

        function test_the_player_sits_beside_the_phone_when_the_card_is_wide() {
            verify(ctl.playerInDevice)
            verify(!playerCard.visible, "no second player")
            verify(ctl.shownCards().every(c => c.id !== "nowPlaying"))
            verify(deviceBody.visible)
            verify(deviceCard.width >= 540, "a phone card in the wide column")
            verify(deviceBody.sideBySide)
            const info = findChild(deviceBody, "deviceInfo")
            const slot = findChild(deviceBody, "devicePlayer")
            const line = findChild(deviceBody, "deviceDivider")
            compare(info.x, 0)
            compare(info.y, 0, "the details start at the card's top")
            compare(line.x, info.width + deviceBody.gap, "the line an even gap from the details")
            compare(slot.x, line.x + 1 + deviceBody.gap, "and from the player")
            compare(slot.x + slot.width, deviceBody.width, "the player reaches the card's edge")
            verify(info.width > 0)
            verify(devicePlayer.active)
            verify(devicePlayer.parent === slot, "inside the phone card")
            // Nothing plays: the calm idle state, level with the middle of
            // the phone's picture.
            const idle = findChild(devicePlayer, "playerIdle")
            verify(idle.visible)
            verify(slot.height < phoneInfo.height)
            compare(slot.y, Math.round((phoneInfo.height - slot.height) / 2))
            compare(deviceBody.height, phoneInfo.height, "the taller side sets the height")
            compare(line.height, deviceBody.height)
        }

        function test_the_player_goes_under_the_details_when_the_card_is_narrow() {
            root.gridWidth = 480
            settle()
            verify(grid.stacked)
            verify(!deviceBody.sideBySide)
            const info = findChild(deviceBody, "deviceInfo")
            const slot = findChild(deviceBody, "devicePlayer")
            const line = findChild(deviceBody, "deviceDivider")
            compare(info.width, deviceBody.width)
            compare(line.y, info.height + deviceBody.gap)
            compare(line.width, deviceBody.width)
            compare(slot.x, 0)
            compare(slot.y, line.y + 1 + deviceBody.gap, "under the line, an even gap")
            compare(slot.width, deviceBody.width)
            compare(deviceBody.height, slot.y + slot.height)
            verify(!playerCard.visible, "still only in the phone card")
            // One column, in order: Chat, then Quick actions, nothing between for the player.
            compare(chatCard.y, deviceCard.y + deviceCard.height + grid.gutter)
            compare(quickCard.y, chatCard.y + chatCard.height + grid.gutter)
        }

        function test_a_small_phone_card_gives_now_playing_its_own_card_back() {
            ctl.setSize("device", "s")
            verify(!ctl.playerInDevice)
            verify(!deviceBody.visible, "one row")
            verify(!devicePlayer.active, "only one place makes the players")
            verify(playerCard.visible)
            compare(playerCard.y, deviceCard.y + deviceCard.height + grid.gutter, "back in its saved place")
            verify(keys("nowPlaying").indexOf("autoHide") >= 0)
            ctl.setSize("device", "l")
            verify(ctl.playerInDevice)
            verify(!playerCard.visible)
            verify(devicePlayer.active)
        }

        function test_a_saved_now_playing_card_is_kept_while_its_player_is_in_the_phone_card() {
            // Hidden before (on a Small phone card), then Medium again.
            ctl.setSize("device", "s")
            ctl.hide("nowPlaying")
            ctl.setSize("device", "m")
            verify(ctl.card("nowPlaying").hidden, "the saved card keeps its settings")
            verify(!playerCard.visible)
            verify(devicePlayer.active, "the player still shows in the phone card")
            gallery.openFor(ctl, grid)
            settle()
            compare(gallery.offHome.length, 0, "Add cards doesn't offer it")
            verify(gallery.onHome.every(c => c.id !== "nowPlaying"), "nor lists it to hide")
            gallery.close()
            compare(keys("nowPlaying").length, 0)
            // Small again: hidden, as it was saved.
            ctl.setSize("device", "s")
            verify(!playerCard.visible)
            compare(gallery.offHome.map(c => c.id).join(), "nowPlaying")
        }

        // By pederbe (#1622): hiding the last card in a column leaves no
        // blank strip; Customize shows every column again.
        function test_empty_columns_stay_available_in_customize() {
            ctl.runMenu("chat", "hide")
            ctl.runMenu("typeOnPhone", "hide")
            compare(deviceCard.width, grid.width)
            compare(span("device"), "0,7")
            verify(ctl.accessibleName("device").indexOf("full width") >= 0)
            ctl.startEditing()
            verify(ctl.accessibleName("device").indexOf("columns 1 to 7") >= 0)
            compare(deviceCard.width, grid.edge(7) - grid.gutter)
            compare(grid.addSpot("chat"), 7)
            ctl.finishEditing()
            compare(deviceCard.width, grid.width)
            verify(ctl.show("typeOnPhone", grid.addSpot("typeOnPhone")))
            compare(typeCard.x, deviceCard.width + grid.gutter)
        }

        function test_gaps_around_and_between_cards() {
            root.gridWidth = 1600
            for (const id of ["quickActions", "typeOnPhone"])
                ctl.runMenu(id, "hide")
            verify(ctl.place("device", { index: 0, x: 1, w: 3 }))
            verify(ctl.place("chat", { index: 1, x: 6, w: 5 }))
            verify(ctl.place("notifications", { index: 2, x: 0, w: 12 }))
            compare(deviceCard.x, 0)
            compare(deviceCard.width, (grid.width + grid.gutter) * 3 / 8 - grid.gutter)
            verify(ctl.accessibleName("chat").indexOf("columns 4 to 8") >= 0)
            compare(chatCard.x, deviceCard.width + grid.gutter)
            compare(chatCard.x + chatCard.width, grid.width)
            compare(feedCard.width, grid.width)
            root.gridWidth = 600
            compare(chatCard.width, grid.width)
            compare(chatCard.y, deviceCard.height + grid.gutter)
            root.gridWidth = 1600
            compare(span("chat"), "6,5")
            compare(chatCard.x, deviceCard.width + grid.gutter)
            ctl.runMenu("chat", "hide")
            compare(deviceCard.width, grid.width)
            ctl.runMenu("notifications", "hide")
            ctl.setIdle("device", true)
            compare(grid.readingOrder.length, 0)
            compare(grid.implicitHeight, 0)
            ctl.setIdle("device", false)
            compare(deviceCard.width, grid.width)
        }

        function test_moves_step_past_the_player_inside_the_phone_card() {
            // Column 1 holds device, Now playing (inside the phone card),
            // Quick actions, Notifications.
            verify(!entry("device", "up").enabled)
            verify(entry("quickActions", "up").enabled)
            const before = ids().join()
            ctl.moveCard("quickActions", "up")
            compare(Preferences.homeOps.length, 1, "one change")
            compare(lastOp().op, "place")
            verify(ids().indexOf("quickActions") < ids().indexOf("device"), "above the phone, not just past Now playing")
            compare(quickCard.y, 0)
            ctl.undo()
            compare(ids().join(), before, "one undo step")

            ctl.startEditing()
            settle()
            deviceCard.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Space)
            keyClick(Qt.Key_Down)
            verify(ids().indexOf("device") > ids().indexOf("quickActions"), "the picked-up card shows where it would go")
            keyClick(Qt.Key_Space)
            compare(ctl.picked, "")
            verify(ids().indexOf("device") > ids().indexOf("quickActions"))
            compare(deviceCard.y, quickCard.y + quickCard.height + grid.gutter)
        }

        function test_add_cards_lists_hidden_cards_and_adds_one_to_the_shortest_column() {
            ctl.hide("chat")
            gallery.openFor(ctl, grid)
            settle()
            compare(gallery.offHome.map(c => c.id).join(), "chat")
            // Where Home is lowest for it: the right side, under Type on phone.
            compare(grid.addSpot("chat"), 7)
            const add = findChild(gallery, "galleryAdd_chat")
            verify(add)
            mouseClick(add)
            compare(lastOp().op, "show")
            compare(lastOp().x, 7)
            verify(chatCard.visible)
            compare(chatCard.y, typeCard.y + typeCard.height + grid.gutter)
            compare(gallery.offHome.length, 0)
            // The cards on Home are listed with Hide; the phone card isn't hideable.
            settle()
            verify(!findChild(gallery, "galleryHide_device").visible)
            mouseClick(findChild(gallery, "galleryHide_notifications"))
            verify(!feedCard.visible)
        }

        function test_choose_saves_the_order_and_keeps_one_item_on() {
            chooser.openFor(ctl, "quickActions")
            settle()
            compare(chooser.order.join(), "mirror,sendFiles,sendClipboard,findPhone")
            mouseClick(findChild(chooser, "chooseCheck_findPhone"))
            compare(lastOp().op, "setItems")
            compare(ctl.itemsOf("quickActions").join(), "mirror,sendFiles,sendClipboard,findPhone")
            settle()
            mouseClick(findChild(chooser, "chooseDown_mirror"))
            compare(ctl.itemsOf("quickActions").join(), "sendFiles,mirror,sendClipboard,findPhone")
            settle()
            mouseClick(findChild(chooser, "chooseCheck_mirror"))
            settle()
            mouseClick(findChild(chooser, "chooseCheck_sendClipboard"))
            settle()
            mouseClick(findChild(chooser, "chooseCheck_findPhone"))
            compare(ctl.itemsOf("quickActions").join(), "sendFiles")
            const before = Preferences.homeOps.length
            settle()
            mouseClick(findChild(chooser, "chooseCheck_sendFiles"))
            compare(Preferences.homeOps.length, before, "the last item stays on")
            compare(ctl.itemsOf("quickActions").join(), "sendFiles")
        }

        function test_reset_offers_undo() {
            ctl.setSize("chat", "l")
            ctl.reset()
            compare(ctl.card("chat").size, "m")
            compare(toastSpy.count, 1)
            compare(toastSpy.signalArguments[0][0], "Home reset")
            ctl.undoToast(toastSpy.signalArguments[0][1])
            compare(ctl.card("chat").size, "l")
        }

        function test_size_chips_in_edit_mode() {
            ctl.startEditing()
            const sizes = findChild(chatCard, "cardSizes")
            verify(sizes.visible)
            compare(sizes.value, "m")
            sizes.picked("s")
            compare(ctl.card("chat").size, "s")
            verify(!findChild(deviceCard, "cardHide").visible)
        }

        function test_full_now_playing_layout_expands_player_on_home() {
            Preferences.mediaLayout = "full"
            MediaList.append({
                deviceId: "phone1",
                playerId: "spotify",
                app: "Spotify",
                title: "Song",
                artist: "Artist",
                art: "",
                playing: true,
                canPlay: true,
                canPause: true,
                canNext: true,
                canPrevious: true,
                canSeek: false, volumeSteps: false,
                duration: -1,
                position: -1,
                positionAt: 0
            })
            MediaList.revision += 1
            try {
                settle()
                verify(devicePlayer.active)
                compare(devicePlayer.expanded, true)
                const controls = findChild(devicePlayer, "expandedMediaControls")
                const volumeRow = findChild(devicePlayer, "mediaVolumeRow")
                verify(controls !== null && controls.visible, "Full layout shows expanded transport controls on Home")
                verify(volumeRow !== null && volumeRow.visible, "Full layout shows volume row on Home")

                Preferences.mediaLayout = "compact"
                settle()
                compare(devicePlayer.expanded, false)
                verify(!volumeRow.visible, "Compact layout hides volume row on Home")
            } finally {
                MediaList.clear()
                MediaList.revision += 1
                Preferences.mediaLayout = "compact"
            }
        }
    }
}
