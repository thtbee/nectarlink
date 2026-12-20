// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// The Messages page keeps its lists steady while the phone's are read again:
// choosing a conversation (which reads it) or a new text doesn't move the
// list, and opening a conversation doesn't redraw its messages as they load.
Item {
    id: root
    width: 900
    height: 600

    MessagesPage {
        id: page
        anchors.fill: parent
        deviceId: "phone"
        deviceName: "Pixel"
    }

    function find(item, name) {
        if (item.objectName === name)
            return item
        const kids = item.children
        for (let i = 0; i < kids.length; i++) {
            const found = find(kids[i], name)
            if (found)
                return found
        }
        return null
    }

    function threadRows(count, unreadFrom) {
        const out = []
        for (let i = 0; i < count; i++) {
            out.push({
                id: "t" + i, title: "Person " + i, addresses: "+1555" + i, snippet: "hello " + i,
                date: 1000000 - i, unread: i >= unreadFrom ? 2 : 0, group: false, photo: "",
                isChat: false, app: "", appName: "SMS", appIcon: "", canReply: true, lastSender: "", active: true
            })
        }
        return out
    }

    // Oldest first, as the page gets them.
    function messageRows(count, firstId) {
        const out = []
        for (let i = 0; i < count; i++) {
            out.push({
                id: "m" + (firstId + i), body: "text " + (firstId + i), date: 5000000 + (firstId + i) * 60000,
                outgoing: i % 3 === 0, status: "", images: [], audios: [], attachments: 0, sender: null, code: null
            })
        }
        return out
    }

    TestCase {
        name: "MessagesList"
        when: windowShown

        function init() {
            Messages.thread = ""
            MessageItems.setMessages([])
            MessageThreads.setThreads(root.threadRows(40, 20))
            wait(50)
        }

        // Reading a conversation takes it off the unread list; the list stays where it was.
        function test_choosing_a_conversation_low_in_the_list_does_not_scroll_the_list() {
            const list = root.find(page, "threadList")
            verify(list)
            compare(list.count, 40)
            list.contentY = 900
            wait(30)
            const y = list.contentY
            const row = list.itemAtIndex(Math.floor(y / 72) + 3)
            verify(row, "a row in view")
            const id = row.thread.id
            // What the phone's reading does to the list: that one is read, and a newer text moves another to the top.
            const next = root.threadRows(40, 20)
            next[id.substring(1) * 1].unread = 0
            next[39].date = 2000000
            MessageThreads.setThreads(next.sort((a, b) => b.date - a.date))
            wait(50)
            compare(list.contentY, y)
            compare(list.count, 40)
            // The row that was read is the same item, only changed.
            const same = list.itemAtIndex(Math.floor(y / 72) + 4)
            verify(same)
        }

        function test_a_selected_conversation_and_the_rows_are_not_built_again() {
            const list = root.find(page, "threadList")
            list.contentY = 500
            wait(30)
            const first = list.itemAtIndex(Math.floor(list.contentY / 72) + 2)
            verify(first)
            MessageThreads.setThreads(root.threadRows(40, 10))
            wait(50)
            compare(list.itemAtIndex(Math.floor(list.contentY / 72) + 2), first)
        }

        function test_a_conversation_opens_at_its_newest_message_and_stays_there() {
            MessageItems.setMessages(root.messageRows(100, 0))
            Messages.thread = "t3"
            wait(100)
            const list = root.find(page, "messageList")
            verify(list)
            compare(list.count, 100)
            const newest = list.itemAtIndex(0)
            verify(newest, "the newest bubble")
            const bottom = list.contentItem.mapToItem(root, 0, newest.y + newest.height).y
            const view = list.mapToItem(root, 0, list.height).y
            verify(Math.abs(bottom + 8 - view) < 4, "the newest is at the bottom of the view")

            // Pictures arriving, a refresh, and a new text: no bubble is built again.
            const created = []
            for (let i = 0; i < 6; i++)
                created.push(list.itemAtIndex(i))
            const rows = root.messageRows(100, 0)
            rows[99].images = ["file:///nowhere.jpg"]
            rows[98].body = "changed"
            MessageItems.setMessages(rows)
            wait(50)
            for (let i = 0; i < 6; i++)
                compare(list.itemAtIndex(i + 0), created[i])
            const more = root.messageRows(101, 0)
            MessageItems.setMessages(more)
            wait(50)
            compare(list.count, 101)
            const latest = list.itemAtIndex(0)
            const latestBottom = list.contentItem.mapToItem(root, 0, latest.y + latest.height).y
            verify(Math.abs(latestBottom + 8 - view) < 4, "a new text shows at the bottom")
        }

        function test_older_messages_loaded_do_not_move_what_is_in_view() {
            MessageItems.setMessages(root.messageRows(60, 40))
            Messages.thread = "t4"
            wait(100)
            const list = root.find(page, "messageList")
            list.contentY -= 400
            wait(30)
            const probe = list.itemAtIndex(list.indexAt(100, list.contentY + 100))
            verify(probe)
            const before = list.contentItem.mapToItem(root, 0, probe.y).y
            const id = probe.message.id
            MessageItems.setMessages(root.messageRows(100, 0))
            wait(100)
            const after = list.itemAtIndex(list.indexAt(100, list.contentY + 100))
            verify(after)
            fuzzyCompare(list.contentItem.mapToItem(root, 0, list.itemAtIndex(index_of(list, id)).y).y, before, 1)
        }

        function index_of(list, id) {
            for (let i = 0; i < list.count; i++) {
                const item = list.itemAtIndex(i)
                if (item && item.message.id === id)
                    return i
            }
            return -1
        }

        function test_switching_conversations_opens_the_other_at_its_newest() {
            MessageItems.setMessages(root.messageRows(100, 0))
            Messages.thread = "t1"
            wait(100)
            const list = root.find(page, "messageList")
            list.contentY -= 1500
            wait(30)
            MessageItems.setMessages(root.messageRows(80, 1000))
            let inserts = 0
            const inserted = () => inserts++
            list.model.rowsInserted.connect(inserted)
            try {
                Messages.thread = "t2"
                compare(inserts, 0, "the new conversation was already loaded")
            } finally {
                list.model.rowsInserted.disconnect(inserted)
            }
            wait(100)
            const newest = list.itemAtIndex(0)
            verify(newest)
            compare(newest.message.id, "m1079")
            const bottom = list.contentItem.mapToItem(root, 0, newest.y + newest.height).y
            const view = list.mapToItem(root, 0, list.height).y
            verify(Math.abs(bottom + 8 - view) < 4)
        }

        // A clicked notification's text is brought into view.
        function test_a_message_brought_into_view_by_a_notification_is_shown() {
            MessageItems.setMessages(root.messageRows(100, 0))
            Messages.thread = "t3"
            wait(100)
            const list = root.find(page, "messageList")
            Messages.focusMessage = "m12"
            wait(100)
            const item = list.itemAtIndex(index_of(list, "m12"))
            verify(item, "its bubble is built")
            const top = list.contentItem.mapToItem(list, 0, item.y).y
            verify(top >= -1 && top + item.height <= list.height + 1, "and inside the view")
            Messages.focusMessage = ""
        }

        // Searching asks the app, which also finds Chinese names by pinyin and
        // folds case and width itself: the page passes the query as typed and
        // the conversation's names apart from the rest.
        function test_search_goes_through_the_app_matcher() {
            const field = root.find(page, "threadSearch")
            verify(field)
            field.text = "  PERSON 7 "
            compare(page.shownThreads.length, 1)
            compare(page.shownThreads[0].title, "Person 7")
            compare(AppController.lastTextMatch.query, "PERSON 7")
            verify(AppController.lastTextMatch.names.startsWith("Person "))
            verify(AppController.lastTextMatch.plain.indexOf("hello ") > 0)
            field.text = ""
            compare(page.shownThreads.length, 40)
        }

        function test_search_switches_model_and_returns_to_message_threads() {
            const list = root.find(page, "threadList")
            const field = root.find(page, "threadSearch")
            const empty = root.find(page, "emptyThreads")
            verify(list && field && empty)
            compare(list.model, MessageThreads)
            compare(list.count, 40)

            field.text = "PERSON 7"
            wait(50)
            verify(list.model !== MessageThreads)
            compare(list.count, 1)
            verify(!empty.visible)

            field.text = "no-such-person-xyz"
            wait(50)
            compare(list.count, 0)
            verify(empty.visible)

            field.text = ""
            wait(50)
            compare(list.model, MessageThreads)
            compare(list.count, 40)
            verify(!empty.visible)
        }

        function test_unread_badge_state_tracks_model_properties() {
            const btn = root.find(page, "markAllReadButton")
            verify(btn)
            const read = root.threadRows(5, 5)
            MessageThreads.setThreads(read)
            compare(MessageThreads.hasUnread, false)
            compare(MessageThreads.hasFreshOrMarked, false)
            verify(!btn.enabled)

            // Unread on the phone only (fresh === 0): enabled only when read state syncs.
            read[2].unread = 3
            read[2].fresh = 0
            MessageThreads.setThreads(read)
            compare(MessageThreads.hasUnread, true)
            compare(MessageThreads.hasFreshOrMarked, false)
            Preferences.markReadOnPhone = false
            verify(!btn.enabled)
            Preferences.markReadOnPhone = true
            verify(btn.enabled)
            Preferences.markReadOnPhone = false

            // Fresh badge enables Mark all as read without syncing.
            read[2].fresh = 1
            MessageThreads.setThreads(read)
            compare(MessageThreads.hasFreshOrMarked, true)
            verify(btn.enabled)
        }

        function test_text_of_returns_oldest_first_and_skips_empty_bodies() {
            const rows = [
                { id: "m1", body: "first", date: 1000, outgoing: false, status: "", images: [], audios: [], attachments: 0, sender: null, code: null },
                { id: "m2", body: "", date: 2000, outgoing: false, status: "", images: [], audios: [], attachments: 0, sender: null, code: null },
                { id: "m3", body: "third", date: 3000, outgoing: true, status: "", images: [], audios: [], attachments: 0, sender: null, code: null }
            ]
            MessageItems.setMessages(rows)
            compare(page.textOf(["m3", "m2", "m1"]), "first\nthird")
            compare(page.messageOrder.join(","), "m1,m2,m3")
            compare(MessageItems.indexOfId("m3"), 0)
            compare(MessageItems.indexOfId("m1"), 2)
        }

        function test_older_message_load_updates_prev_metadata_in_place() {
            const noon = new Date(2026, 5, 10, 12, 0, 0).getTime()
            const latest = [
                { id: "m2", body: "later today", date: noon, outgoing: false, status: "", images: [], audios: [], attachments: 0, sender: "Alice", code: null }
            ]
            MessageItems.setMessages(latest)
            Messages.thread = "t9"
            wait(50)
            const list = root.find(page, "messageList")
            const bubble = list.itemAtIndex(0)
            verify(bubble)
            compare(bubble.message.id, "m2")
            compare(bubble.message.hasPrev, false)
            compare(bubble.newDay, true)

            const withOlder = [
                { id: "m1", body: "earlier today", date: noon - 60000, outgoing: false, status: "", images: [], audios: [], attachments: 0, sender: "Alice", code: null },
                latest[0]
            ]
            MessageItems.setMessages(withOlder)
            wait(50)
            compare(list.count, 2)
            compare(list.itemAtIndex(0), bubble, "existing bubble delegate is reused")
            compare(bubble.message.hasPrev, true)
            compare(bubble.message.prevSender, "Alice")
            compare(bubble.newDay, false)
            compare(bubble.showSender, false)
        }
    }
}
