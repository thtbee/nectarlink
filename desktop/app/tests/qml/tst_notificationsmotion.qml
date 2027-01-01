// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// How the Notifications page moves (docs/technical/motion.md): a dismissal is
// asked for in the click, the row goes and the others close the gap, and what
// opens above the list takes its rows along. Where things start and end.
Item {
    id: root
    width: 100
    height: 100

    ListModel { id: notes }
    Window {
        id: win
        property bool placing: false
        width: 900
        height: 700
        NotificationsPage {
            id: page
            anchors.fill: parent
            notificationModel: notes
        }
    }

    function note(key, more) {
        return Object.assign({ deviceId: "d", deviceName: "Pixel 9", key: key, app: "app." + key, appName: "App " + key,
                 title: "Title " + key, text: "Something somebody wrote", sub: "", when: Date.now(), iconUrl: "", imageId: "",
                 actions: "[]", replyAction: "r", replyLabel: "", replies: "[]", otpCode: "", live: "", ongoing: false,
                 groupCount: 1, groupIndex: 0, groupExpanded: false, groupSummary: "" }, more || {})
    }

    TestCase {
        name: "NotificationsMotion"
        when: windowShown

        readonly property ListView list: findChild(page, "notificationsRepeater")
        readonly property ListGlides glides: findChild(page, "rowGlides")

        function initTestCase() {
            win.show()
            verify(waitForRendering(win.contentItem, 3000))
        }
        function init() {
            NotificationList.reset()
            DeviceList.clear()
            DeviceList.append({ deviceId: "d", name: "Pixel 9", kind: "phone" })
            DeviceList.revision += 1
            Appearance.reduceMotion = false
            win.placing = true
            fill(["a", "b", "c", "d", "e"].map(k => root.note(k)))
            settle()
            win.placing = false
        }
        function cleanup() {
            findChild(page, "searchInput").text = ""
            Appearance.reduceMotion = true
        }
        function fill(rows) {
            notes.clear()
            for (const row of rows)
                notes.append(row)
            counted()
        }
        function counted() {
            NotificationList.count = notes.count
            NotificationList.visibleCount = notes.count
            NotificationList.hasDismissible = notes.count > 0
        }
        function settle() {
            // Made first: a row only glides once it has been there a moment.
            list.forceLayout()
            wait(130)
            tryVerify(still, 2000, "nothing moves any more")
        }
        function still() {
            if (glides.fresh || glides.offset !== 0)
                return false
            for (let i = 0; i < list.count; i++) {
                const row = list.itemAtIndex(i)
                if (row && (row.glide.moving || row.layer.enabled || row.opacity !== 1))
                    return false
            }
            return true
        }
        function drawnY(item) { return item.mapToItem(win.contentItem, 0, 0).y }
        function row(i) { list.forceLayout(); return list.itemAtIndex(i) }

        function test_a_dismissal_acts_in_the_click_and_the_others_close_the_gap() {
            const gone = row(1), next = row(2), was = drawnY(next), high = gone.height + list.spacing
            mouseClick(findChild(gone, "dismissButton"))
            compare(NotificationList.dismissCalls.length, 1)
            compare(NotificationList.dismissCalls[0].key, "b")
            notes.remove(1)
            counted()
            list.forceLayout()
            verify(next.glide.moving && Math.abs(drawnY(next) - was) < 6, "from " + was + ": " + drawnY(next))
            verify(gone.visible, "still seen going")
            tryVerify(still, 2000)
            compare(drawnY(next), was - high)
        }

        // Another message in the same chat takes its row to the top, made anew while the old one goes.
        function test_a_reply_being_written_moves_up_with_its_row() {
            row(1).startReply()
            row(1).replyText = "On my w"
            notes.remove(1)
            notes.insert(0, root.note("b", { text: "Are you there?" }))
            verify(row(0).replying)
            compare(row(0).replyText, "On my w")
            verify(!row(0).replyChanged, "still to the same one")
            row(0).replyText = "On my way"
            tryVerify(still, 2000)
            compare(row(0).replyText, "On my way")

            // Sent or closed, it doesn't come back.
            row(0).endReply()
            notes.remove(0)
            notes.insert(1, root.note("b"))
            tryVerify(still, 2000)
            verify(!row(1).replying)
        }

        // Its row gone for a moment, back as another chat's: the reply says so before it goes.
        function test_a_reply_whose_row_came_back_as_another_chats_says_so() {
            row(1).startReply()
            row(1).replyText = "For b"
            notes.remove(1)
            tryVerify(still, 2000)
            notes.insert(1, root.note("b", { title: "Somebody else" }))
            compare(row(1).replyText, "For b")
            verify(row(1).replyChanged)
            row(1).endReply()
        }

        // Dismissed, the bar to undo it comes above the list: the ones that stay go down with it.
        function test_the_undo_bar_takes_the_rows_and_their_card_along() {
            const first = row(0), was = drawnY(first)
            NotificationList.undoLabel = "Dismissed from Chat"
            tryVerify(() => glides.offset !== 0, 1000)
            verify(drawnY(first) < was + 30, "from where it was: " + (drawnY(first) - was))
            verify(!list.clip, "and whole")
            tryVerify(still, 2000)
            const down = drawnY(first) - was
            verify(down > 40, "down by the bar: " + down)
            NotificationList.undoLabel = ""
            tryVerify(() => glides.offset !== 0, 1000)
            tryVerify(still, 2000)
            compare(drawnY(first), was)
        }

        function test_a_new_one_comes_in_on_top() {
            const first = row(0), was = drawnY(first)
            notes.insert(0, root.note("new"))
            counted()
            const made = row(0)
            verify(made.glide.moving && made.opacity < 0.5)
            verify(first.glide.moving && Math.abs(drawnY(first) - was) < 6)
            tryVerify(still, 2000)
        }

        function test_a_group_opens_one_after_the_other() {
            for (let i = 1; i < 4; i++)
                notes.insert(i, root.note("g" + i, { app: "app.a", groupCount: 4, groupIndex: i, groupExpanded: true }))
            counted()
            row(1)
            verify(row(1).glide.moving && row(3).glide.moving)
            compare(row(3).opacity, 0)
            tryVerify(() => row(1).opacity > row(3).opacity, 1000)
            tryVerify(still, 2000)
        }

        function test_the_last_one_is_seen_going() {
            win.placing = true
            fill([root.note("only")])
            settle()
            win.placing = false
            notes.clear()
            counted()
            verify(list.visible && !list.enabled)
            verify(findChild(page, "emptyState").visible, "what's said instead is there at once")
            tryVerify(() => !list.visible, 1000)
            // One that comes meanwhile finds its list.
            notes.append(root.note("next"))
            counted()
            verify(list.visible && list.enabled)
            compare(findChild(list, "listCard").opacity, 1)
            settle()
        }

        function test_a_search_and_scrolling_move_nothing() {
            win.placing = true
            const many = []
            for (let i = 0; i < 40; i++)
                many.push(root.note("n" + i))
            fill(many)
            settle()
            win.placing = false
            for (let i = 0; i < 12; i++) {
                list.contentY += 60
                list.forceLayout()
                for (let k = 0; k < list.count; k++)
                    verify(!list.itemAtIndex(k) || !list.itemAtIndex(k).glide.moving, "row " + k)
                wait(12)
            }
            list.positionViewAtBeginning()
            settle()
            findChild(page, "searchInput").text = "n3"
            fill(many.filter(n => n.key.includes("n3")))
            row(0)
            for (let i = 0; i < 5; i++) {
                verify(!row(0).glide.moving && !row(1).glide.moving && row(1).opacity === 1)
                wait(16)
            }
        }

        function test_a_reply_opens_with_the_keyboard_in_it() {
            const first = row(0), second = row(1)
            findChild(first, "replyButton").clicked()
            const input = findChild(first, "replyInput")
            verify(input.activeFocus, "at once")
            input.text = "Yes"
            keyClick(Qt.Key_Return)
            compare(NotificationList.replyCalls.length, 1)
            verify(!first.replying)
            settle()
            verify(findChild(first, "replyButton").visible)
        }

        function test_with_reduced_motion_nothing_travels() {
            Appearance.reduceMotion = true
            const next = row(2), was = drawnY(next), high = row(1).height + list.spacing
            notes.remove(1)
            counted()
            list.forceLayout()
            compare(drawnY(next), was - high)
            NotificationList.undoLabel = "Dismissed"
            wait(20)
            compare(glides.offset, 0)
            settle()
        }
    }
}
