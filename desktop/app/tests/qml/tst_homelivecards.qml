// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// The live cards on an arranged Home (Del on Discord): the call, the webcam,
// what waits to send and the transfers. They're there only while something
// is going on, and take no space otherwise. A Home saved before they could be
// arranged gets them at the top, across every column (as home_layout.rs
// loads it), and looks just as it did while they have nothing to show. In
// Customize they show faded with what they're for, and move and resize like
// the other cards, but can't be hidden.
Item {
    id: root
    width: 1000
    height: 1000

    property bool onCall: false
    property bool streaming: false
    property int waiting: 0
    property int transfers: 0

    HomeLayoutController {
        id: ctl
        deviceId: "phone-live"
        deviceName: "Pixel 9"
    }

    HomeGrid {
        id: grid
        width: 960
        height: implicitHeight
        controller: ctl
        // Cards jump to their places, so positions read right away.
        allowMotion: false

        HomeCardFrame {
            id: callCard
            cardId: "call"
            controller: ctl
            ownHeader: true
            available: root.onCall
            restingNote: "Shows during a call"
            Rectangle { width: parent.width; height: root.onCall ? 120 : 0; color: "transparent" }
        }
        HomeCardFrame {
            id: webcamCard
            cardId: "webcam"
            controller: ctl
            ownHeader: true
            available: root.streaming
            restingNote: "Shows while the phone is this PC's webcam"
            Rectangle { width: parent.width; height: root.streaming ? (webcamCard.size === "s" ? 50 : 300) : 0; color: "transparent" }
        }
        HomeCardFrame {
            id: queueCard
            cardId: "sendQueue"
            controller: ctl
            available: root.waiting > 0
            restingNote: "Shows while something waits to send"
            readonly property int limit: ctl.countFor("sendQueue", size)
            Rectangle {
                width: parent.width
                height: 40 * (queueCard.limit < 0 ? root.waiting : Math.min(root.waiting, queueCard.limit))
                color: "transparent"
            }
        }
        HomeCardFrame {
            id: transfersCard
            cardId: "transfers"
            controller: ctl
            available: root.transfers > 0
            restingNote: "Shows while files are on their way"
            readonly property int limit: ctl.countFor("transfers", size)
            Rectangle {
                width: parent.width
                height: 50 * (transfersCard.limit < 0 ? root.transfers : Math.min(root.transfers, transfersCard.limit))
                color: "transparent"
            }
        }
        HomeCardFrame {
            id: deviceCard
            cardId: "device"
            controller: ctl
            hero: true
            Rectangle { width: parent.width; height: 160; color: "transparent" }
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

    TestCase {
        name: "HomeLiveCards"
        when: windowShown

        readonly property var live: ["call", "webcam", "sendQueue", "transfers"]
        readonly property var liveCards: [callCard, webcamCard, queueCard, transfersCard]
        readonly property var otherCards: [deviceCard, chatCard, quickCard, typeCard, feedCard]

        // The stub's default is a Home saved before the live cards; this is
        // how Rust loads it: the live cards first, across every column, new.
        function migrated() {
            const l = JSON.parse(JSON.stringify(Preferences.homeCatalogData.default))
            const front = live.map(id => ({ id: id, lane: 0, size: "m", wide: true, "new": true, x: 0, w: 12 }))
            l.cards = front.concat(l.cards)
            return l
        }
        function ids() {
            return ctl.layout.cards.map(c => c.id)
        }
        function keys(cardId) {
            return ctl.menuEntries(cardId).filter(e => !e.separator).map(e => e.key)
        }
        function lastOp() {
            return Preferences.homeOps.length > 0 ? Preferences.homeOps[Preferences.homeOps.length - 1] : null
        }
        function span(id) {
            const c = ctl.card(id)
            return [c.x, c.w].join()
        }
        function settle() {
            waitForRendering(root, 1000)
            wait(30)
        }
        // Where every other card is, as "id x,y,width".
        function others() {
            return otherCards.filter(c => c.visible).map(c => c.cardId + " " + [c.x, c.y, c.width].join()).join(" | ")
        }

        function init() {
            ctl.cancelPick()
            if (ctl.editing)
                ctl.finishEditing()
            root.onCall = false
            root.streaming = false
            root.waiting = 0
            root.transfers = 0
            Preferences.resetHomeStub()
            settle()
        }

        function useMigrated() {
            Preferences.homePut("phone-live", migrated())
            Preferences.homeChanged()
            settle()
        }

        function test_a_home_saved_before_looks_the_same_while_nothing_is_going_on() {
            // As saved, with no live cards in it at all.
            const before = others()
            const beforeHeight = grid.implicitHeight
            useMigrated()
            compare(ids().slice(0, 4), live, "the live cards come first")
            for (const card of liveCards) {
                verify(!card.visible, card.cardId + " has nothing to show")
                verify(card.resting)
            }
            compare(others(), before, "every other card is where it was")
            compare(grid.implicitHeight, beforeHeight)
            compare(deviceCard.y, 0)
        }

        function test_a_live_card_shows_at_the_top_across_every_column() {
            useMigrated()
            root.transfers = 2
            settle()
            verify(transfersCard.visible)
            compare(transfersCard.x, 0)
            compare(transfersCard.y, 0)
            compare(transfersCard.width, grid.width)
            compare(deviceCard.y, transfersCard.height + grid.gutter, "the rest go under it")
            compare(chatCard.y, transfersCard.height + grid.gutter)
            root.onCall = true
            settle()
            compare(callCard.y, 0, "the call comes first")
            compare(transfersCard.y, callCard.height + grid.gutter)
            root.onCall = false
            root.transfers = 0
            settle()
            compare(deviceCard.y, 0, "gone again: no space kept")
            compare(grid.readingOrder[0], "device")
        }

        function test_customize_shows_each_as_a_quiet_placeholder() {
            useMigrated()
            ctl.startEditing()
            settle()
            for (const card of liveCards) {
                verify(card.visible, card.cardId + " shows to be placed")
                verify(card.resting)
                tryCompare(card, "opacity", 0.6)
                verify(card.fresh, card.cardId + " is new")
                const title = findChild(card, "cardTitle")
                verify(title.visible && title.text.length > 0, card.cardId + " names itself")
                verify(card.height > 0)
                verify(!findChild(card, "cardHide").visible, card.cardId + " can't be hidden")
            }
            compare(findChild(callCard, "cardTitle").text, "Call")
            compare(findChild(transfersCard, "cardTitle").text, "Transfers")
            compare(callCard.y, 0)
            compare(deviceCard.y, transfersCard.y + transfersCard.height + grid.gutter, "the rest sit under them")
            ctl.finishEditing()
            settle()
            for (const card of liveCards)
                verify(!card.visible, card.cardId + " has nothing to show again")
            compare(deviceCard.y, 0)
        }

        function test_a_card_with_its_own_header_names_itself_only_while_arranging() {
            useMigrated()
            root.onCall = true
            settle()
            verify(callCard.visible)
            verify(!findChild(callCard, "cardHeader").visible, "the call card has its own heading")
            ctl.startEditing()
            settle()
            verify(findChild(callCard, "cardHeader").visible)
            verify(!callCard.resting)
            compare(callCard.opacity, 1, "live while arranging: not faded")
        }

        function test_the_menu_moves_and_resizes_but_never_hides() {
            useMigrated()
            compare(keys("transfers").join(), "up,down,left,right,wider,narrower,size:s,size:m,customize")
            compare(keys("sendQueue").join(), "up,down,left,right,wider,narrower,size:s,size:m,customize")
            compare(keys("webcam").join(), "up,down,left,right,wider,narrower,size:s,size:m,customize")
            compare(keys("call").join(), "up,down,left,right,wider,narrower,customize", "one size")
            const small = ctl.menuEntries("transfers").find(e => e.key === "size:s")
            verify(small.label.indexOf("3") >= 0, "Small says how many it shows")
        }

        function test_arranging_moves_a_live_card_under_the_others() {
            useMigrated()
            root.transfers = 4
            ctl.startEditing()
            settle()
            // Narrower, then down past the cards in its columns: keys, as a drag would.
            transfersCard.forceActiveFocus(Qt.TabFocusReason)
            for (let i = 0; i < 5; i++)
                keyClick(Qt.Key_Left, Qt.ShiftModifier)
            compare(span("transfers"), "0,7")
            compare(lastOp().op, "place")
            keyClick(Qt.Key_Down)
            keyClick(Qt.Key_Down)
            verify(ids().indexOf("transfers") > ids().indexOf("device"), "under the phone")
            verify(transfersCard.y > deviceCard.y)
            compare(transfersCard.x, 0)
            const steps = Preferences.homeOps.length
            keyClick(Qt.Key_Delete)
            verify(transfersCard.visible, "Delete doesn't hide it")
            verify(ctl.card("transfers").hidden !== true)
            compare(Preferences.homeOps.length, steps + 1, "asked, and refused")
            ctl.finishEditing()
            settle()
            verify(transfersCard.visible, "still there while files move")
            compare(deviceCard.y, 0, "the phone is at the top now")
            root.transfers = 0
            settle()
            verify(!transfersCard.visible)
            compare(chatCard.y, 0)
        }

        function test_dragging_a_placeholder_places_it() {
            useMigrated()
            ctl.startEditing()
            settle()
            // The call's placeholder, from its bottom edge (clear of the
            // resize strip) down onto the phone card.
            const from = callCard.mapToItem(root, callCard.width / 2, callCard.height - 12)
            const to = deviceCard.mapToItem(root, deviceCard.width / 2, deviceCard.height / 2)
            mousePress(root, from.x, from.y)
            mouseMove(root, from.x + 4, from.y + 10, -1, Qt.LeftButton)
            mouseMove(root, to.x, to.y, -1, Qt.LeftButton)
            verify(ctl.holding)
            compare(grid.heldId, "call")
            compare(Preferences.homeOps.length, 0, "nothing is saved while it's held")
            mouseRelease(root, to.x, to.y)
            verify(!ctl.holding)
            compare(Preferences.homeOps.length, 1, "one drop, one step")
            compare(lastOp().op, "place")
            compare(lastOp().card, "call")
            verify(ids().indexOf("call") > ids().indexOf("transfers"), "below the other live cards now")
            verify(callCard.y > 0)
        }

        function test_small_shows_the_latest_few() {
            useMigrated()
            root.transfers = 6
            root.waiting = 5
            settle()
            compare(transfersCard.limit, -1, "Medium: every one")
            const tall = transfersCard.height
            ctl.setSize("transfers", "s")
            settle()
            compare(transfersCard.limit, 3)
            verify(transfersCard.height < tall)
            ctl.stepSize("sendQueue", -1)
            compare(ctl.card("sendQueue").size, "s")
            compare(queueCard.limit, 3)
            ctl.setSize("call", "s")
            compare(ctl.card("call").size, "m", "the call has one size")
        }

        function test_the_handles_resize_a_live_card() {
            useMigrated()
            root.waiting = 2
            ctl.startEditing()
            settle()
            const right = findChild(queueCard, "resizeRight")
            verify(right.visible)
            const p = right.mapToItem(root, 6, 10)
            mousePress(root, p.x, p.y)
            mouseMove(root, p.x - 400, p.y, -1, Qt.LeftButton)
            mouseRelease(root, p.x - 400, p.y)
            compare(span("sendQueue"), "0,7", "400 px is five columns")
            verify(findChild(callCard, "resizeRight").visible)
            verify(!findChild(callCard, "resizeBottom").visible, "one size: no bottom edge")
            verify(findChild(transfersCard, "resizeBottom").visible)
        }
    }
}
