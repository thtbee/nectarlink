// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// How Messages moves (docs/technical/motion.md): what comes and goes is seen
// doing it, what stays closes the gap, and a conversation read on, scrolled or
// searched for is just there. Where things start and end, not the curves.
Item {
    id: root
    width: 100
    height: 100

    Window {
        id: win
        property bool placing: false
        width: 900
        height: 620
        MessagesPage {
            id: page
            anchors.fill: parent
            deviceId: "phone"
            deviceName: "Pixel"
        }
    }

    function threadRows(count) {
        const out = []
        for (let i = 0; i < count; i++)
            out.push({ id: "t" + i, title: "Person " + i, addresses: "+1555" + i, snippet: "hello " + i,
                       date: 1000000 - i, unread: 0, group: false, photo: "", isChat: false, app: "", appName: "SMS",
                       appIcon: "", canReply: true, lastSender: "", active: true })
        return out
    }
    function message(id, body, at, outgoing, status) {
        return { id: id, body: body, date: 5000000 + at * 600000, outgoing: outgoing === true, status: status || "",
                 images: [], audios: [], attachments: 0, sender: null, code: null }
    }
    // Oldest first, ten minutes apart, so each has its own time under it.
    function messageRows(from, to) {
        const out = []
        for (let i = from; i < to; i++)
            out.push(message("m" + i, "text " + i, i, i % 3 === 0))
        return out
    }

    TestCase {
        name: "MessagesMotion"
        when: windowShown

        readonly property ListView threads: findChild(page, "threadList")
        readonly property ListView list: findChild(page, "messageList")

        function initTestCase() {
            win.show()
            verify(waitForRendering(win.contentItem, 3000))
        }
        function init() {
            win.placing = true
            Appearance.reduceMotion = false
            Messages.thread = ""
            Messages.messages = "[]"
            Messages.archivedThreads = "[]"
            Messages.kept = "[]"
            Messages.hasAttachment = false
            Messages.more = false
            page.archivedExpanded = false
            Messages.threads = JSON.stringify(root.threadRows(8))
            settle()
            win.placing = false
        }
        function cleanup() { Appearance.reduceMotion = true }

        // Past what has only just been made or shown.
        function settle() {
            // Made first: a row only glides once it has been there a moment.
            for (const view of [threads, list]) view.forceLayout()
            wait(130)
            tryVerify(still, 2000, "nothing moves any more")
        }
        function rows(view) {
            const out = []
            for (let i = 0; i < view.count; i++) {
                const item = view.itemAtIndex(i)
                if (item)
                    out.push(item)
            }
            return out
        }
        function moving(view) { return rows(view).filter(r => r.glide.moving) }
        function still() {
            for (const name of ["threadGlides", "messageGlides"]) {
                const glides = findChild(page, name)
                if (glides.fresh || glides.offset !== 0)
                    return false
            }
            return moving(threads).length === 0 && moving(list).length === 0
                && !list.layer.enabled && rows(threads).concat(rows(list)).every(r => !r.layer.enabled && r.opacity === 1)
        }
        function drawnY(item) { return item.mapToItem(win.contentItem, 0, 0).y }
        function show(messages) { Messages.messages = JSON.stringify(messages) }
        function open(thread, messages) {
            show(messages)
            Messages.thread = thread
            settle()
        }

        function test_a_new_message_comes_from_below_and_the_others_make_room() {
            open("t1", root.messageRows(0, 30))
            const last = list.itemAtIndex(0), was = drawnY(last)
            show(root.messageRows(0, 31))
            list.forceLayout()
            const made = list.itemAtIndex(0)
            compare(made.message.id, "m30")
            verify(made.glide.moving && made.opacity < 0.5)
            verify(last.glide.moving && Math.abs(drawnY(last) - was) < 6, "from where it was: " + was + ", " + drawnY(last))
            tryVerify(still, 2000)
            compare(drawnY(last), was - made.height)
        }

        // Shown at once as "Sending…", then as the phone lists it, with an ID of its own.
        function test_a_sent_text_stays_the_same_bubble_when_the_phone_has_it() {
            open("t1", root.messageRows(0, 10))
            const before = root.messageRows(0, 10)
            show(before.concat([root.message("local:1:1", "On my way", 10, true, "pending")]))
            list.forceLayout()
            const bubble = list.itemAtIndex(0)
            verify(bubble.glide.moving, "it comes in")
            settle()
            show(before.concat([root.message("4711", "On my way", 10, true)]))
            list.forceLayout()
            compare(list.itemAtIndex(0), bubble)
            compare(bubble.message.id, "4711")
            verify(!bubble.glide.moving && bubble.opacity === 1, "and doesn't come again")
            compare(list.count, 11)
            // Still so once more is said, and what's said next is a row of its own.
            show(before.concat([root.message("4711", "On my way", 10, true), root.message("local:2:2", "On my way", 11, true, "pending")]))
            list.forceLayout()
            compare(list.count, 12)
            compare(list.itemAtIndex(1), bubble)
            settle()
        }

        // The first one ever said to somebody: there's no other to know it by.
        function test_the_very_first_text_doesnt_come_twice() {
            open("t1", [root.message("local:1:1", "Hello", 10, true, "pending")])
            settle()
            const bubble = list.itemAtIndex(0)
            show([root.message("4711", "Hello", 10, true)])
            list.forceLayout()
            compare(list.itemAtIndex(0), bubble)
            compare([chatOffset(), list.opacity, bubble.opacity], [0, 1, 1])
        }

        function test_scrolling_and_older_messages_move_nothing() {
            Messages.more = true
            open("t1", root.messageRows(100, 200))
            for (let i = 0; i < 14; i++) {
                list.contentY -= 45
                list.forceLayout()
                compare(moving(list).length, 0, "scrolled " + i)
                wait(12)
            }
            const probe = list.itemAtIndex(list.indexAt(50, list.contentY + 200))
            const was = drawnY(probe)
            for (const from of [50, 48]) {
                show(root.messageRows(from, 200))
                list.forceLayout()
                compare(moving(list).length, 0)
                compare(drawnY(probe), was)
                for (let i = 0; i < 6; i++) {
                    wait(16)
                    compare(moving(list).length, 0, "older ones come in above, frame " + i)
                    compare(drawnY(probe), was)
                }
            }
            // At the very top, where they come in above what's first.
            list.positionViewAtEnd()
            wait(150)
            show(root.messageRows(40, 200))
            list.forceLayout()
            compare(moving(list).length, 0)
        }

        function test_a_deleted_message_leaves_and_the_others_close_the_gap() {
            open("t1", root.messageRows(0, 30))
            const above = list.itemAtIndex(4), was = drawnY(above), gone = list.itemAtIndex(3), by = gone.height
            show(root.messageRows(0, 30).filter(m => m.id !== "m26"))
            list.forceLayout()
            verify(above.glide.moving && Math.abs(drawnY(above) - was) < 6)
            verify(gone.visible, "still seen going")
            tryVerify(still, 2000)
            compare(drawnY(above), was + by)
        }

        function test_another_conversation_comes_as_a_whole() {
            open("t1", root.messageRows(0, 30))
            show(root.messageRows(500, 540))
            Messages.thread = "t3"
            verify(list.opacity < 0.5 && list.layer.enabled, "it comes in")
            const newest = list.itemAtIndex(0)
            compare(newest.message.id, "m539")
            verify(drawnY(newest) > list.mapToItem(win.contentItem, 0, 0).y + newest.y - list.contentY - 1, "from below, further down in the list")
            compare(moving(list).length, 0, "its messages don't each move")
            const input = findChild(page, "composeBodyInput")
            tryVerify(() => input.activeFocus, 100, "it can be written in at once")
            // On to another one in the middle of it.
            show(root.messageRows(700, 720))
            Messages.thread = "t0"
            verify(chatOffset() < 0, "from above, as that's further up: " + chatOffset())
            settle()
            compare(chatOffset(), 0)
            compare(list.opacity, 1)
        }
        function chatOffset() { return drawnY(list) - list.parent.mapToItem(win.contentItem, 0, list.y).y }

        // Read from the phone a moment after it's opened.
        function test_a_conversation_read_later_comes_when_its_there() {
            open("t1", root.messageRows(0, 30))
            show([])
            Messages.thread = "t3"
            wait(40)
            show(root.messageRows(500, 540))
            verify(list.opacity < 0.5)
            compare(moving(list).length, 0)
            settle()
        }

        function test_another_conversation_with_the_same_words_isnt_the_same() {
            open("t1", [root.message("1", "a", 0), root.message("local:1", "ok", 1, true, "pending")])
            const bubble = list.itemAtIndex(0)
            show([root.message("7", "b", 0), root.message("8", "ok", 1, true)])
            Messages.thread = "t2"
            settle()
            verify(list.itemAtIndex(0) !== bubble)
            compare(Object.keys(page.rowIds).length, 0)
        }

        function test_a_conversation_goes_and_one_moves_up() {
            const c = threads.itemAtIndex(4), was = drawnY(c)
            const left = root.threadRows(8).filter(t => t.id !== "t2")
            Messages.threads = JSON.stringify(left)
            threads.forceLayout()
            verify(c.glide.moving && Math.abs(drawnY(c) - was) < 6)
            tryVerify(still, 2000)
            compare(drawnY(c), was - 72)
            // A new text brings the last of them to the top.
            const last = left.pop()
            Messages.threads = JSON.stringify([last].concat(left))
            threads.forceLayout()
            const first = threads.itemAtIndex(0)
            compare(first.thread.id, "t7")
            verify(first.glide.moving && threads.itemAtIndex(1).glide.moving)
            verify(first.opacity < 0.5 && drawnY(first) < threads.mapToItem(win.contentItem, 0, 72).y, "in its new place, not through the others")
            tryVerify(still, 2000)
        }

        // One that's going isn't opened any more, by a click or by a key.
        function test_a_conversation_on_its_way_out_takes_nothing() {
            for (const ms of [20, 70, 110]) {
                Messages.threads = JSON.stringify(root.threadRows(8))
                settle()
                const row = threads.itemAtIndex(2), at = row.mapToItem(win.contentItem, 150, 20)
                row.forceActiveFocus(Qt.TabFocusReason)
                verify(row.activeFocus)
                Messages.asked = []
                Messages.threads = JSON.stringify(root.threadRows(8).filter(t => t.id !== "t2"))
                threads.forceLayout()
                wait(ms)
                mouseClick(win.contentItem, at.x, at.y)
                keyClick(Qt.Key_Return)
                verify(Messages.lastAsk("openThread") !== "t2", "after " + ms + " ms")
            }
            settle()
            const next = threads.itemAtIndex(2), at = next.mapToItem(win.contentItem, 150, 36)
            mouseClick(win.contentItem, at.x, at.y)
            compare(Messages.lastAsk("openThread"), "t3")
        }

        function test_a_search_is_there_at_once() {
            const search = findChild(page, "threadSearch")
            search.text = "Person 5"
            threads.forceLayout()
            compare(threads.count, 1)
            compare(moving(threads).length, 0)
            wait(120)
            search.text = ""
            threads.forceLayout()
            compare(threads.count, 8)
            compare(moving(threads).length, 0)
            verify(rows(threads).every(r => r.opacity === 1))
            settle()
        }

        function test_the_archived_ones_open_and_the_rest_goes_along() {
            Messages.archivedThreads = JSON.stringify(root.threadRows(2).map((t, i) => Object.assign(t, { id: "a" + i })))
            settle()
            const first = threads.itemAtIndex(0), was = drawnY(first)
            page.archivedExpanded = true
            tryVerify(() => threads.mapToItem(win.contentItem, 0, 0).y > was + 100, 1000)
            verify(drawnY(first) < was + 60, "drawn from where it was: " + drawnY(first))
            verify(!threads.clip, "and not cut off on its way")
            tryVerify(still, 2000)
            verify(threads.clip)
            compare(drawnY(first), was + 2 * 72 + 5)
            page.archivedExpanded = false
            tryVerify(() => !findChild(page, "archivedList").visible, 2000)
            tryVerify(still, 2000)
            compare(drawnY(first), was)
        }

        function test_a_picture_to_send_comes_between_and_the_messages_go_up() {
            open("t1", root.messageRows(0, 30))
            const last = list.itemAtIndex(0), was = drawnY(last)
            Messages.hasAttachment = true
            verify(Math.abs(drawnY(last) - was) < 10, "from where it was: " + (drawnY(last) - was))
            tryVerify(still, 2000)
            compare(drawnY(last), was - 72)
            Messages.hasAttachment = false
            tryVerify(still, 2000)
            compare(drawnY(last), was)
        }

        function test_a_text_that_waits_is_let_go_of() {
            Messages.kept = JSON.stringify([1, 2].map(i => ({ id: i, to: "+1" + i, name: "", body: "b", attachment: false, state: "draft" })))
            settle()
            const first = threads.itemAtIndex(0), was = drawnY(first)
            findChild(findChild(page, "keptText_1"), "dropKept").clicked()
            tryVerify(() => Messages.lastAsk("dropKept") === 1, 1000)
            tryVerify(still, 2000)
            compare(drawnY(first), was - 56)
            verify(findChild(page, "keptText_2") !== null)
        }

        function test_with_reduced_motion_nothing_travels() {
            Appearance.reduceMotion = true
            open("t1", root.messageRows(0, 30))
            const last = list.itemAtIndex(0), was = drawnY(last)
            show(root.messageRows(0, 31))
            list.forceLayout()
            compare(drawnY(last), was - list.itemAtIndex(0).height)
            verify(!last.glide.moving)
            show(root.messageRows(500, 540))
            Messages.thread = "t3"
            compare(chatOffset(), 0)
            tryCompare(list, "opacity", 1, 1000)
            settle()
        }
    }
}
