// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// Home you can arrange (#476): the cards sit in columns in list order, the
// "…" menu and the keys change the layout through Preferences (one undo step
// each), a picked-up card moves with the arrows and Escape puts it back,
// hiding offers Undo, and Add cards and Choose what it shows work without
// dragging. Now playing sits inside the phone card (beside the details, or
// under them when the card is narrow) unless the phone card is Small.
Item {
    id: root
    width: 1000
    height: 1000

    property bool nothingPlays: false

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
            width: parent.width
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
            waitForRendering(root, 1000)
            wait(30)
        }

        function init() {
            gallery.close()
            chooser.close()
            ctl.cancelPick()
            if (ctl.editing)
                ctl.finishEditing()
            root.nothingPlays = false
            grid.width = 960
            Preferences.resetHomeStub()
            toastSpy.clear()
            menuSpy.clear()
            chooseSpy.clear()
            tryCompare(grid, "order", ids().join(","))
            settle()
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

        function test_cards_sit_in_columns_in_list_order() {
            compare(grid.lanes, 2)
            compare(ctl.lanes, 2)
            compare(deviceCard.x, 0)
            compare(chatCard.y, 0)
            verify(chatCard.x >= deviceCard.width + grid.gutter)
            // The left column stacks in list order, the gutter between cards;
            // Now playing is inside the phone card, so Quick actions is next.
            compare(quickCard.y, deviceCard.y + deviceCard.height + grid.gutter)
            compare(typeCard.y, chatCard.y + chatCard.height + grid.gutter)
            compare(grid.implicitHeight, feedCard.y + feedCard.height)
            // Tab and screen readers read the cards in list order.
            tryCompare(grid, "order", ids().join(","))
            compare(grid.frames.map(f => f.cardId).join(), ids().join())
        }

        function test_the_menu_offers_only_what_the_card_can_do() {
            compare(keys("chat").join(), "up,down,lane:0,size:s,size:m,size:l,hide,customize")
            verify(!entry("chat", "up").enabled, "chat is first in its column")
            verify(entry("chat", "down").enabled)
            verify(entry("chat", "size:m").checked)
            verify(!entry("chat", "size:l").checked)
            verify(keys("notifications").indexOf("wide") >= 0)
            compare(keys("nowPlaying").length, 0, "inside the phone card, Now playing has no menu of its own")
            verify(keys("quickActions").indexOf("choose") >= 0)
            verify(keys("device").indexOf("hide") < 0, "the phone card can't be hidden")
            compare(keys("typeOnPhone").filter(k => k.startsWith("size:")).join(), "size:s,size:m")
            ctl.startEditing()
            verify(keys("chat").indexOf("customize") < 0, "already customizing")
        }

        function test_menu_actions_change_the_layout() {
            ctl.runMenu("chat", "size:l")
            compare(lastOp().op, "setSize")
            compare(lastOp().size, "l")
            compare(ctl.card("chat").size, "l")

            ctl.runMenu("chat", "down")
            compare(lastOp().op, "move")
            compare(lastOp().dir, "down")
            verify(ids().indexOf("chat") > ids().indexOf("typeOnPhone"))
            tryCompare(grid, "order", ids().join(","))

            ctl.runMenu("chat", "lane:0")
            compare(lastOp().op, "set")
            compare(ctl.card("chat").lane, 0)
            compare(chatCard.x, 0)

            ctl.runMenu("notifications", "wide")
            verify(ctl.card("notifications").wide)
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
            compare(ctl.card("chat").lane, 0, "the picked-up card shows where it would go")
            compare(chatCard.x, 0)
            compare(Preferences.homeOps.length, 0, "nothing is saved until it's dropped")
            keyClick(Qt.Key_Space)
            compare(ctl.picked, "")
            compare(Preferences.homeOps.length, 1)
            compare(lastOp().op, "set")
            compare(ctl.card("chat").lane, 0)
            verify(Preferences.homeCanUndo, "one drop is one undo step")
        }

        function test_escape_puts_a_picked_up_card_back() {
            ctl.startEditing()
            chatCard.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Space)
            keyClick(Qt.Key_Left)
            keyClick(Qt.Key_Escape)
            compare(ctl.picked, "")
            compare(ctl.card("chat").lane, 1)
            compare(Preferences.homeOps.length, 0)
            verify(ctl.editing, "Escape cancelled the move, not edit mode")
        }

        function test_keys_move_resize_widen_and_hide() {
            ctl.startEditing()
            chatCard.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Down, Qt.AltModifier)
            compare(lastOp().op, "move")
            compare(lastOp().dir, "down")
            compare(lastOp().lanes, 2)
            verify(ids().indexOf("chat") > ids().indexOf("typeOnPhone"))

            feedCard.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_BracketRight)
            compare(lastOp().op, "stepSize")
            compare(lastOp().by, 1)
            compare(ctl.card("notifications").size, "l")
            keyClick(Qt.Key_BracketLeft)
            compare(ctl.card("notifications").size, "m")
            keyClick(Qt.Key_W)
            compare(lastOp().op, "setWide")
            verify(ctl.card("notifications").wide)
            keyClick(Qt.Key_Delete)
            compare(lastOp().op, "hide")
            verify(!feedCard.visible)
            compare(toastSpy.count, 1)
        }

        function test_tab_goes_card_to_card_in_reading_order() {
            ctl.startEditing()
            deviceCard.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Tab)
            verify(chatCard.activeFocus)
            keyClick(Qt.Key_Tab)
            verify(quickCard.activeFocus, "past Now playing, which is inside the phone card")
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
            grid.width = 480
            settle()
            compare(grid.lanes, 1)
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
            // One column, in reading order: the phone card, then Chat.
            compare(chatCard.y, deviceCard.y + deviceCard.height + grid.gutter)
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

        function test_moves_step_past_the_player_inside_the_phone_card() {
            // Column 1 holds device, Now playing (inside the phone card),
            // Quick actions, Notifications.
            verify(!entry("device", "up").enabled)
            verify(entry("quickActions", "up").enabled)
            const before = ids().join()
            ctl.moveCard("quickActions", "up")
            compare(Preferences.homeOps.length, 1, "one change")
            compare(lastOp().op, "set")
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
            const lane = grid.shortestLane()
            const add = findChild(gallery, "galleryAdd_chat")
            verify(add)
            mouseClick(add)
            compare(lastOp().op, "show")
            compare(lastOp().lane, lane)
            verify(chatCard.visible)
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
            verify(!findChild(chatCard, "cardWide").visible, "chat can't be wide")
            settle()
            mouseClick(findChild(feedCard, "cardWide"))
            verify(ctl.card("notifications").wide)
            verify(!findChild(deviceCard, "cardHide").visible)
        }
    }
}
