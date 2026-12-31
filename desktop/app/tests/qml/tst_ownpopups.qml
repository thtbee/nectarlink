// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// NectarLink's own pop-ups for phone notifications (Discussion #1732): which
// show, how long, what happens while someone is busy with one, and that the
// window takes the keyboard only for a reply.
Item {
    id: root
    width: 500
    height: 300

    OwnPopupsWindow {
        id: win
        transientParent: null
    }

    // A window whose pictures the desktop takes as the test says.
    QtObject {
        id: covered
        property int asked: 0
        signal frameSwapped()
        function update() { asked += 1 }
    }
    SeenFrames { id: sight; window: covered }

    Component { id: appsSheet; OwnPopupAppsSheet {} }

    function popup(id, more) {
        return Object.assign({
            id: String(id), title: "Title " + id, text: "Paid 12.00 at the bakery", source: "Bank · Pixel 9",
            icon: "", image: "", actions: [], canReply: false, replyLabel: "", progress: null, alert: 0
        }, more || {})
    }
    function show(list) { OwnPopups.items = JSON.stringify(list) }

    TestCase {
        name: "OwnPopups"
        when: windowShown

        function init() {
            Preferences.ownPopupSeconds = 0
            OwnPopups.reset()
            win.arrange()
            mouseMove(root, 1, 1)
        }
        function cleanup() {
            for (const id of win.order)
                if (card(id) && card(id).writing)
                    card(id).endReply()
            OwnPopups.reset()
        }

        function card(id) { return findChild(win.contentItem, "ownPopup:" + id) }
        function within(id, name) { return findChild(card(id), name) }

        function test_the_window_is_there_only_with_a_pop_up() {
            verify(!win.visible)
            root.show([root.popup(1)])
            tryVerify(() => win.visible)
            verify(card(1) !== null)
            OwnPopups.items = "[]"
            tryVerify(() => !win.visible)
        }

        function test_they_wait_out_of_sight_while_held_and_their_time_stands_still() {
            Preferences.ownPopupSeconds = 1
            OwnPopups.held = true
            root.show([root.popup(1)])
            wait(1500)
            verify(!win.visible)
            compare(OwnPopups.calls.length, 0, "its time hasn't started")
            OwnPopups.held = false
            tryVerify(() => win.visible)
            tryVerify(() => OwnPopups.calls.length === 1, 4000)
            compare(OwnPopups.calls[0], ["timeUp", "1"])
        }

        function test_a_covered_windows_time_stands_still() {
            covered.asked = 0
            sight.active = true
            tryVerify(() => covered.asked > 0)
            verify(!sight.seen)
            covered.frameSwapped()
            wait(400)
            verify(!sight.seen, "one picture is the last before it was covered, or a slow desktop's")
            // Each picture it asks for is taken.
            const take = () => covered.frameSwapped()
            covered.askedChanged.connect(take)
            tryVerify(() => sight.seen, 3000)
            covered.askedChanged.disconnect(take)
            tryVerify(() => !sight.seen, 3000)
            sight.active = false
        }

        function test_this_window_is_seen_by_its_own_pictures() {
            root.show([root.popup(1)])
            tryVerify(() => win.visible)
            sight.window = win
            sight.active = true
            tryVerify(() => sight.seen, 3000)
            sight.active = false
            verify(!sight.seen)
            sight.window = covered
        }

        function test_the_app_picker_says_what_holds_here() {
            const apps = NotificationList.apps
            NotificationList.apps = JSON.stringify([{ app: "com.bank", name: "Bank", icon: "", rule: "show" }])
            const sheet = createTemporaryObject(appsSheet, root)
            sheet.open()
            tryVerify(() => findChild(sheet, "ownPopupsWait") !== null)
            const says = findChild(sheet, "ownPopupsWait")
            verify(says.text.indexOf("covers") < 0)
            OwnPopups.tellsFullScreen = false
            verify(says.text.indexOf("covers") > 0)
            sheet.close()
            NotificationList.apps = apps
        }

        function test_until_closed_they_stay() {
            root.show([root.popup(1)])
            wait(1500)
            verify(win.visible)
            compare(OwnPopups.calls.length, 0)
        }

        function test_a_few_show_and_the_others_wait_their_turn() {
            root.show([6, 5, 4, 3, 2, 1].map(id => root.popup(id)))
            tryCompare(win, "waiting", 2)
            verify(card(6) !== null && card(3) !== null)
            verify(card(2) === null)
            verify(findChild(win.contentItem, "popupsFooter").visible)
            OwnPopups.drop("6")
            tryVerify(() => card(2) !== null)
        }

        function test_nothing_moves_in_while_a_reply_is_written() {
            root.show([root.popup(1, { canReply: true })])
            tryVerify(() => card(1) !== null)
            card(1).startReply()
            verify(win.writing)
            verify(win.takesKeys, "the window takes the keyboard for it")
            within(1, "popupReplyInput").text = "On my way"
            root.show([root.popup(2), root.popup(1, { canReply: true, text: "Changed" })])
            compare(win.order, ["1"])
            compare(within(1, "popupReplyInput").text, "On my way", "what was written stays")
            compare(within(1, "popupText").text, "Changed")
            card(1).send()
            compare(OwnPopups.calls, [["reply", "1", "On my way"]])
            verify(!win.takesKeys)
            tryVerify(() => card(2) !== null)
        }

        // Read or taken back on the phone, or another chat's by now: what was written stays.
        function test_a_reply_being_written_stays_when_its_notification_goes_data() {
            return [{ tag: "copied, closed with Esc", by: "esc" }, { tag: "closed with the cross", by: "cross" },
                    { tag: "Clear all", by: "all" }]
        }
        function test_a_reply_being_written_stays_when_its_notification_goes(data) {
            Preferences.ownPopupSeconds = 1
            root.show([root.popup(2), root.popup(1, { canReply: true, image: "a.pic", actions: [{ id: "a", title: "Archive" }] })])
            tryVerify(() => card(1) !== null && card(2) !== null)
            card(1).startReply()
            const input = within(1, "popupReplyInput")
            input.text = "On my way"
            root.show([root.popup(3), root.popup(2)])
            verify(card(1) !== null, "it's still there")
            compare(within(1, "popupReplyInput"), input)
            compare(input.text, "On my way")
            verify(card(3) === null, "what's new waits")
            compare(win.waiting, 1)
            verify(within(1, "popupGone").visible)
            compare(card(1).popup.title, "Title 1")
            verify(!within(1, "popupText").visible, "what it said goes")
            card(1).send()
            compare(OwnPopups.calls, [], "it can't be sent")
            compare(input.text, "On my way")
            within(1, "popupSend").clicked()
            compare(input.selectedText, "On my way", "copied")
            // Also as the only one.
            root.show([])
            verify(card(1) !== null && win.writing)
            root.show([root.popup(3), root.popup(2)])

            if (data.by === "esc")
                card(1).endReply()
            else if (data.by === "cross")
                within(1, "popupDismiss").clicked()
            else
                win.clearAll()
            tryVerify(() => card(1) === null)
            verify(!win.takesKeys)
            compare(OwnPopups.calls.filter(c => c[1] === "1").length, 0)
            if (data.by !== "all") {
                tryVerify(() => card(3) !== null, 5000, "the others go on")
                tryVerify(() => OwnPopups.calls.some(c => c[0] === "timeUp"), 5000, "and their time")
            }
        }

        function test_a_reply_that_comes_too_late_is_kept() {
            root.show([root.popup(1, { canReply: true })])
            tryVerify(() => card(1) !== null)
            card(1).startReply()
            within(1, "popupReplyInput").text = "On my way"
            OwnPopups.replies = false
            card(1).send()
            verify(card(1).writing)
            compare(within(1, "popupReplyInput").text, "On my way")
        }

        function test_a_pop_up_for_another_chat_doesnt_get_the_reply() {
            root.show([root.popup(1, { canReply: true })])
            tryVerify(() => card(1) !== null)
            card(1).startReply()
            within(1, "popupReplyInput").text = "For Sam"
            // The same notification, for another chat: a pop-up of its own.
            root.show([root.popup(2, { canReply: true, title: "Alex" })])
            verify(card(1).gone)
            compare(within(1, "popupReplyInput").text, "For Sam")
            card(1).send()
            compare(OwnPopups.calls, [], "nor does Alex")
            card(1).endReply()
            tryVerify(() => card(2) !== null)
            tryVerify(() => card(1) === null)
            compare(within(2, "popupReplyInput").text, "")
            verify(!card(2).writing)
        }

        function test_an_empty_reply_isnt_sent() {
            root.show([root.popup(1, { canReply: true })])
            tryVerify(() => card(1) !== null)
            card(1).startReply()
            within(1, "popupReplyInput").text = "   "
            card(1).send()
            compare(OwnPopups.calls.length, 0)
            verify(card(1).writing)
            card(1).endReply()
            verify(!card(1).writing)
        }

        function test_its_buttons_and_a_code() {
            root.show([root.popup(1, { actions: [{ id: "copy_otp", title: "Copy code" }, { id: "a", title: "Archive" }] })])
            tryVerify(() => card(1) !== null)
            compare(within(1, "popupAction:copy_otp").variant, "tonal")
            within(1, "popupAction:copy_otp").clicked()
            compare(OwnPopups.calls, [["act", "1", "copy_otp"]])
        }

        function test_dismiss_by_button_and_by_key() {
            root.show([root.popup(2), root.popup(1)])
            tryVerify(() => card(1) !== null)
            within(1, "popupDismiss").clicked()
            tryVerify(() => OwnPopups.calls.length === 1)
            compare(OwnPopups.calls[0], ["dismiss", "1"])
            card(2).dismissed()
            tryVerify(() => OwnPopups.calls.length === 2)
            compare(OwnPopups.calls[1], ["dismiss", "2"])
        }

        function test_news_starts_its_time_again_and_a_quiet_change_doesnt() {
            Preferences.ownPopupSeconds = 15
            root.show([root.popup(1)])
            tryVerify(() => card(1) !== null)
            card(1).secondsLeft = 5
            root.show([root.popup(1, { text: "Quietly" })])
            compare(card(1).secondsLeft, 5)
            root.show([root.popup(1, { text: "News", alert: 1 })])
            compare(card(1).secondsLeft, 15)
        }

        function test_it_doesnt_take_the_keyboard_by_itself() {
            root.show([root.popup(1)])
            tryVerify(() => win.visible)
            verify(!win.takesKeys)
            verify((win.flags & Qt.WindowDoesNotAcceptFocus) !== 0)
            OwnPopups.asked++
            tryVerify(() => win.takesKeys)
            win.handBack()
            verify(!win.takesKeys)
        }

        function test_it_keeps_to_its_corner() {
            AppController.workAreaForTest = { x: 0, y: 40, width: 1600, height: 860 }
            root.show([root.popup(1)])
            tryVerify(() => win.visible)
            compare(win.x, 1600 / win.dpr - win.width - win.sideMargin)
            compare(win.y, 40 / win.dpr + win.edgeMargin)
            OwnPopups.atTop = false
            win.place()
            compare(win.y, Math.round(900 / win.dpr - win.height - win.edgeMargin))
            const plain = win.edgeMargin
            Preferences.nectarIslandPosition = "right"
            Preferences.nectarIslandEdge = "bottom"
            verify(win.edgeMargin > plain, "clear of the Island in that corner")
            Preferences.nectarIslandPosition = "center"
            Preferences.nectarIslandEdge = "top"
            AppController.workAreaForTest = null
        }
    }
}
