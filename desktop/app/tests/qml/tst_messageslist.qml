// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
                outgoing: (firstId + i) % 3 === 0, status: "", images: [], audios: [], attachments: 0, sender: null, code: null
            })
        }
        return out
    }

    TestCase {
        name: "MessagesList"
        when: windowShown

        function init() {
            Messages.thread = ""
            Messages.messages = "[]"
            Messages.threads = JSON.stringify(root.threadRows(40, 20))
            wait(50)
        }

        // Without the permission on the phone, the page says where to allow it.
        function test_a_phone_that_doesnt_allow_texting_says_where_to_allow_it() {
            Messages.threads = "[]"
            Messages.status = "unsupported"
            AppController.featureStates = { "messages.sms": { state: "locked", action: "grantPermission", target: "sms" } }
            AppController.capsRevision++
            const body = root.find(page, "emptyBody")
            verify(body)
            compare(body.text, "Open NectarLink on your phone and allow this in Settings.")
            Messages.status = "off"
            compare(body.text, "Turn on Messages in Settings.")
            Messages.status = "ready"
            AppController.featureStates = ({})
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
            Messages.threads = JSON.stringify(next.sort((a, b) => b.date - a.date))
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
            Messages.threads = JSON.stringify(root.threadRows(40, 10))
            wait(50)
            compare(list.itemAtIndex(Math.floor(list.contentY / 72) + 2), first)
        }

        function test_a_conversation_opens_at_its_newest_message_and_stays_there() {
            Messages.messages = JSON.stringify(root.messageRows(100, 0))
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
            Messages.messages = JSON.stringify(rows)
            wait(50)
            for (let i = 0; i < 6; i++)
                compare(list.itemAtIndex(i + 0), created[i])
            const more = root.messageRows(101, 0)
            Messages.messages = JSON.stringify(more)
            wait(50)
            compare(list.count, 101)
            const latest = list.itemAtIndex(0)
            const latestBottom = list.contentItem.mapToItem(root, 0, latest.y + latest.height).y
            verify(Math.abs(latestBottom + 8 - view) < 4, "a new text shows at the bottom")
        }

        // Two from one person a minute apart share one time, under the last.
        function test_messages_that_go_together_have_one_time() {
            const rows = root.messageRows(6, 0)
            rows[5].date += 10 * 60000
            Messages.messages = JSON.stringify(rows)
            Messages.thread = "t3"
            wait(100)
            const list = root.find(page, "messageList")
            const time = (i) => findChild(list.itemAtIndex(5 - i), "messageTime")
            verify(time(0).visible, "one from the other side follows")
            verify(!time(1).visible, "the next one goes with it")
            verify(time(2).visible)
            verify(time(4).visible, "the next came more than five minutes later")
            verify(time(5).visible)
            const first = list.itemAtIndex(4), second = list.itemAtIndex(3)
            compare(second.y - first.y, first.height)
            verify(!page.together({ outgoing: false, sender: "Ann", date: 0 }, { outgoing: false, sender: "Bo", date: 1 }))

            // One that didn't go out says so, wherever it is.
            rows[1].status = "failed"
            Messages.messages = JSON.stringify(rows)
            tryVerify(() => time(1).visible)
            compare(time(1).text, "Not sent")
        }

        function test_older_messages_loaded_do_not_move_what_is_in_view() {
            Messages.messages = JSON.stringify(root.messageRows(60, 40))
            Messages.thread = "t4"
            wait(100)
            const list = root.find(page, "messageList")
            list.contentY -= 400
            wait(30)
            const probe = list.itemAtIndex(list.indexAt(100, list.contentY + 100))
            verify(probe)
            const before = list.contentItem.mapToItem(root, 0, probe.y).y
            const id = probe.message.id
            Messages.messages = JSON.stringify(root.messageRows(100, 0))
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
            Messages.messages = JSON.stringify(root.messageRows(100, 0))
            Messages.thread = "t1"
            wait(100)
            const list = root.find(page, "messageList")
            list.contentY -= 1500
            wait(30)
            Messages.messages = JSON.stringify(root.messageRows(80, 1000))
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

        // Empty because the phone couldn't read it isn't the same as empty.
        function test_a_conversation_that_could_not_be_read_says_so() {
            Messages.thread = "t4"
            const text = root.find(page, "noMessages")
            verify(text.visible)
            compare(text.text, "No messages")
            Messages.readFailed = true
            compare(text.text, "Couldn't load messages")
            Messages.messages = JSON.stringify(root.messageRows(1, 0))
            verify(!text.visible)
            Messages.readFailed = false
        }

        // A clicked notification's text is brought into view.
        function test_a_message_brought_into_view_by_a_notification_is_shown() {
            Messages.messages = JSON.stringify(root.messageRows(100, 0))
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

        function asks(name) { return Messages.asked.filter(a => a[0] === name).length }

        function foundRow(id, thread, extra) {
            return Object.assign({
                id: id, thread: thread, title: "Person " + thread.substring(1), group: false, photo: "",
                text: "tea at five", date: 5000, outgoing: false
            }, extra || {})
        }

        function endSearch() {
            root.find(page, "threadSearch").text = ""
            Messages.found = "[]"
            Messages.searchState = ""
            Messages.moreFound = false
            Messages.moreThreads = false
            Messages.loadingThreads = false
            Messages.newerHidden = false
            Messages.focusMessage = ""
            Messages.aside = ""
            Messages.appFilter = ""
            Messages.asked = []
        }

        // The list goes on past the phone's latest ones: asked for near the end, once at a time.
        function test_older_conversations_are_asked_for_near_the_end() {
            endSearch()
            const list = root.find(page, "threadList")
            Messages.moreThreads = true
            wait(50)
            compare(asks("loadOlderThreads"), 0, "not at the top")
            list.contentY = 900
            compare(asks("loadOlderThreads"), 0)
            list.contentY = list.contentHeight - list.height - 100
            tryVerify(() => asks("loadOlderThreads") > 0)
            Messages.loadingThreads = true
            Messages.asked = []
            list.contentY -= 20
            wait(30)
            compare(asks("loadOlderThreads"), 0, "not while a page is on its way")
            // More of them: the list stays where it is.
            const y = list.contentY
            Messages.threads = JSON.stringify(root.threadRows(80, 80))
            wait(50)
            compare(list.count, 80)
            compare(list.contentY, y)
            endSearch()
        }

        function test_a_list_that_doesnt_fill_the_view_goes_on() {
            endSearch()
            Messages.threads = JSON.stringify(root.threadRows(3, 3))
            Messages.moreThreads = true
            tryVerify(() => asks("loadOlderThreads") > 0)
            endSearch()
        }

        // The phone looks for it, once typing pauses and from two letters on.
        function test_all_messages_are_searched_once_typing_pauses() {
            endSearch()
            const field = root.find(page, "threadSearch")
            field.text = "t"
            wait(400)
            compare(Messages.lastAsk("search"), "t", "ends what was looked for before")
            Messages.asked = []
            field.text = "te"
            field.text = "tea"
            compare(asks("search"), 0)
            tryVerify(() => asks("search") > 0)
            compare(asks("search"), 1)
            compare(Messages.lastAsk("search"), "tea")
            field.text = ""
            compare(Messages.lastAsk("search"), "", "cleared at once")
            endSearch()
        }

        function test_found_messages_stand_under_the_conversations_and_open_there() {
            endSearch()
            const list = root.find(page, "threadList")
            const field = root.find(page, "threadSearch")
            field.text = "person 7"
            Messages.searchState = "searching"
            Messages.found = JSON.stringify([foundRow("sms:9", "t7"), foundRow("mms:4", "t30", { outgoing: true })])
            Messages.searchState = "done"
            wait(50)
            compare(list.count, 1)
            const title = root.find(page, "foundTitle")
            verify(title && title.visible)
            const section = list.footerItem
            verify(section.y >= 72, "under the conversation that matches")
            compare(section.found.length, 2)
            const rows = section.children.filter(c => c.message !== undefined)
            compare(rows.length, 2)
            compare(rows[0].words, "tea at five")
            compare(rows[1].words, "You: tea at five")
            verify(rows[1].Accessible.name.indexOf("Person 30") === 0)

            mouseClick(rows[1])
            compare(Messages.lastAsk("openFound"), "mms:4")
            compare(Messages.thread, "t30")
            compare(page.focusId, "mms:4")
            verify(page.openThread)
            // Again, by keyboard: shown again though nothing else changed.
            page.focusId = ""
            rows[1].forceActiveFocus()
            keyClick(Qt.Key_Return)
            compare(page.focusId, "mms:4")
            endSearch()
            wait(30)
            verify(!root.find(page, "foundTitle").visible)
        }

        // A conversation from further down than the list goes shows its own name and box.
        function test_a_found_conversation_that_isnt_listed_opens_whole() {
            endSearch()
            const old = Object.assign(root.threadRows(1, 1)[0], { id: "t900", title: "Old Friend", archived: false })
            Messages.found = JSON.stringify([foundRow("sms:9", "t900")])
            Messages.searchState = "done"
            Messages.aside = JSON.stringify(old)
            page.openFound(foundRow("sms:9", "t900"))
            verify(page.openThread)
            compare(page.openThread.title, "Old Friend")
            Messages.thread = "t3"
            compare(page.openThread.title, "Person 3")
            endSearch()
        }

        function test_a_conversation_opened_long_ago_leads_back_to_its_newest() {
            endSearch()
            const back = root.find(page, "showNewest")
            Messages.messages = JSON.stringify(root.messageRows(30, 0))
            Messages.thread = "t3"
            verify(!back.visible)
            Messages.newerHidden = true
            verify(back.visible)
            mouseClick(back)
            compare(asks("showNewest"), 1)
            verify(!back.visible)
            endSearch()
        }

        function test_a_search_the_phone_cant_do_says_why() {
            endSearch()
            const field = root.find(page, "threadSearch")
            field.text = "zzz"
            const problem = root.find(page, "foundProblem")
            const again = root.find(page, "searchAgain")
            const empty = root.find(page, "emptyThreads")
            Messages.searchState = "searching"
            verify(!empty.visible, "not before the phone has answered")
            Messages.searchState = "unsupported"
            compare(problem.text, "Update NectarLink on Pixel to search all messages.")
            Messages.searchState = "offline"
            compare(problem.text, "Pixel isn't connected")
            verify(!again.visible)
            Messages.searchState = "failed"
            compare(problem.text, "Couldn't search all messages.")
            verify(again.visible)
            Messages.asked = []
            again.clicked()
            compare(Messages.lastAsk("search"), "zzz")
            Messages.searchState = "done"
            verify(!problem.visible)
            verify(empty.visible)
            endSearch()
        }

        // Up to date, but with its chats only: there are no texts to look through.
        function test_a_phone_that_shares_no_texts_has_no_search_to_explain_data() {
            return [
                { tag: "not allowed there", feature: { state: "locked", action: "grantPermission", target: "sms" }, answer: "unsupported" },
                { tag: "off here", feature: { state: "locked", action: "enableToggle", target: "messages" }, answer: "failed" }
            ]
        }
        function test_a_phone_that_shares_no_texts_has_no_search_to_explain(data) {
            endSearch()
            AppController.featureStates = { "messages.sms": data.feature }
            AppController.capsRevision += 1
            root.find(page, "threadSearch").text = "zzz"
            Messages.searchState = data.answer
            const problem = root.find(page, "foundProblem")
            const again = root.find(page, "searchAgain")
            verify(!problem.visible && !again.visible)
            verify(root.find(page, "emptyThreads").visible, "it says that nothing matches")
            AppController.featureStates = ({})
            AppController.capsRevision += 1
            verify(problem.visible)
            compare(again.visible, data.answer === "failed")
            endSearch()
        }

        // Texts aren't among one app's chats.
        function test_one_apps_chats_have_no_found_texts() {
            endSearch()
            root.find(page, "threadSearch").text = "tea"
            Messages.found = JSON.stringify([foundRow("sms:9", "t7")])
            Messages.searchState = "done"
            verify(root.find(page, "foundTitle").visible)
            Messages.appFilter = "org.example.chat"
            verify(!root.find(page, "foundTitle").visible)
            Messages.appFilter = "sms"
            verify(root.find(page, "foundTitle").visible)
            endSearch()
        }

        function test_more_is_found_near_the_end() {
            endSearch()
            root.find(page, "threadSearch").text = "zzz"
            Messages.found = JSON.stringify([foundRow("sms:9", "t7")])
            Messages.searchState = "done"
            Messages.moreFound = true
            tryVerify(() => asks("loadMoreFound") > 0)
            endSearch()
        }
    }
}
