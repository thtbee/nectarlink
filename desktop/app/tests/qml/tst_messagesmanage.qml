// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Selecting, marking unread and deleting conversations and messages on the Messages
// page: Ctrl+click toggles, Shift+click selects a range, a toolbar acts on the
// selection, Esc cancels, right-click opens a menu, and deleting asks first.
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

    function threadRows(count) {
        const out = []
        for (let i = 0; i < count; i++) {
            out.push({
                id: "t" + i, title: "Person " + i, addresses: "+1555" + i, snippet: "hello " + i,
                date: 1000000 - i, unread: 0, group: false, photo: "", isChat: false, app: "",
                appName: "SMS", appIcon: "", canReply: true, lastSender: "", active: true
            })
        }
        return out
    }

    // Archived conversations, newer than the others so a mix-up shows.
    function archivedRows(count) {
        const out = []
        for (let i = 0; i < count; i++) {
            out.push({
                id: "a" + i, title: "Archived " + i, addresses: "+1666" + i, snippet: "old " + i,
                date: 2000000 - i, unread: 0, group: false, photo: "", isChat: false, app: "",
                appName: "SMS", appIcon: "", canReply: true, lastSender: "", active: true,
                archived: true
            })
        }
        return out
    }

    // Oldest first, as the page gets them.
    function messageRows(count) {
        const out = []
        for (let i = 0; i < count; i++) {
            out.push({
                id: "m" + i, body: "text " + i, date: 5000000 + i * 60000, outgoing: i % 2 === 0,
                status: "", images: [], audios: [], attachments: 0, sender: null, code: null
            })
        }
        return out
    }

    TestCase {
        name: "MessagesManage"
        when: windowShown

        function row(index) {
            return root.find(page, "threadList").itemAtIndex(index)
        }
        function archivedRow(index) {
            return root.find(page, "archivedList").itemAtIndex(index)
        }
        // Two archived conversations, their section opened by a click and laid out.
        function showArchived() {
            Messages.archivedThreads = JSON.stringify(root.archivedRows(2))
            wait(50)
            click(root.find(page, "archivedHeader"))
            verify(page.archivedExpanded)
            tryVerify(() => root.find(page, "archivedList").visible && archivedRow(1) !== null)
            // The fold has played: the rows are where they show.
            wait(300)
        }
        function bubbleOf(id) {
            const list = root.find(page, "messageList")
            for (let i = 0; i < list.count; i++) {
                const item = list.itemAtIndex(i)
                if (item && item.message.id === id)
                    return item
            }
            return null
        }
        function click(item, button, modifiers) {
            mouseClick(item, item.width / 2, item.height / 2, button || Qt.LeftButton, modifiers || Qt.NoModifier)
        }

        function init() {
            Messages.asked = []
            Messages.thread = ""
            Messages.messages = "[]"
            Messages.phoneCanDelete = false
            Messages.currentIsChat = false
            Messages.appFilter = ""
            Messages.availableApps = "[]"
            Messages.archivedThreads = "[]"
            page.archivedExpanded = false
            Messages.threads = JSON.stringify(root.threadRows(10))
            wait(50)
            page.closeChat()
            keyClick(Qt.Key_Escape)
            keyClick(Qt.Key_Escape)
            // A sheet closed by the last test fades out first, and holds the clicks until it has.
            tryVerify(() => !root.find(page, "deleteSheet").visible && !root.find(page, "imageSheet").visible)
        }

        function test_a_plain_click_opens_and_ctrl_click_selects() {
            click(row(2))
            compare(Messages.lastAsk("openThread"), "t2")
            Messages.closeThread()
            compare(page.selectedThreads.length, 0)
            click(row(3), Qt.LeftButton, Qt.ControlModifier)
            compare(page.selectedThreads.join(), "t3")
            compare(Messages.lastAsk("openThread"), "t2", "selecting doesn't open")
            // Now any click toggles.
            click(row(5))
            compare(page.selectedThreads.join(), "t3,t5")
            click(row(3), Qt.LeftButton, Qt.ControlModifier)
            compare(page.selectedThreads.join(), "t5")
        }

        function test_shift_click_selects_a_range() {
            click(row(2), Qt.LeftButton, Qt.ControlModifier)
            click(row(6), Qt.LeftButton, Qt.ShiftModifier)
            compare(page.selectedThreads.join(), "t2,t3,t4,t5,t6")
        }

        function test_escape_cancels_the_selection_and_the_button_starts_one() {
            click(root.find(page, "selectThreads"))
            click(row(1))
            click(row(4))
            compare(page.selectedThreads.join(), "t1,t4")
            keyClick(Qt.Key_Escape)
            compare(page.selectedThreads.length, 0)
            // Not selecting any more: a click opens.
            click(row(1))
            compare(Messages.lastAsk("openThread"), "t1")
        }

        function test_the_toolbar_marks_unread_and_deletes_the_selection() {
            click(row(1), Qt.LeftButton, Qt.ControlModifier)
            click(row(2), Qt.LeftButton, Qt.ShiftModifier)
            click(root.find(page, "unreadSelected"))
            compare(Messages.lastAsk("markThreadsUnread"), '["t1","t2"]')
            compare(page.selectedThreads.length, 0, "the selection is done with")

            click(row(5), Qt.LeftButton, Qt.ControlModifier)
            click(row(6), Qt.LeftButton, Qt.ControlModifier)
            click(root.find(page, "deleteSelected"))
            const sheet = root.find(page, "deleteSheet")
            verify(sheet.opened, "asks first")
            compare(Messages.lastAsk("deleteThreads"), undefined)
            click(root.find(page, "confirmDelete"))
            compare(Messages.lastAsk("deleteThreads"), '["t5","t6"]')
            compare(Messages.askedDevice, "phone")
            verify(!sheet.opened)
            compare(page.selectedThreads.length, 0)
        }

        // Marking unread names the messages chosen, and asks for those.
        function test_selected_messages_are_marked_unread_by_count() {
            Messages.messages = JSON.stringify(root.messageRows(8))
            Messages.thread = "t1"
            wait(100)
            click(bubbleOf("m2"), Qt.LeftButton, Qt.ControlModifier)
            click(bubbleOf("m4"), Qt.LeftButton, Qt.ControlModifier)
            const labels = page.messageEntries(page.selectedMessages, true).map(e => e.label)
            verify(labels.some(l => l.indexOf("unread") >= 0 && l.indexOf("conversation") < 0), labels.join("|"))
            click(root.find(page, "unreadSelectedMessages"))
            compare(Messages.lastAsk("markMessagesUnread"), '["m2","m4"]')
            compare(Messages.askedDevice, "phone")
            compare(page.selectedMessages.length, 0)
        }

        // A phone that deletes when asked: the user picks, each time, between deleting there too
        // and only on this PC; cancelling does neither.
        function test_a_phone_that_deletes_is_asked_each_time() {
            Messages.phoneCanDelete = true
            click(row(1), Qt.LeftButton, Qt.ControlModifier)
            click(root.find(page, "deleteSelected"))
            const sheet = root.find(page, "deleteSheet")
            verify(sheet.opened)
            verify(root.find(page, "confirmDeleteOnPhone").visible)
            verify(root.find(page, "confirmDeleteHere").visible)
            verify(!root.find(page, "confirmDelete").visible, "no single button when there are two choices")
            compare(root.find(page, "confirmDeleteOnPhone").text, "Delete here and on the phone")
            compare(root.find(page, "confirmDeleteHere").text, "Remove from this PC only")
            compare(Messages.lastAsk("deleteThreads"), undefined, "nothing is deleted until chosen")

            click(root.find(page, "cancelDelete"))
            tryVerify(() => !sheet.visible)
            compare(Messages.lastAsk("deleteThreads"), undefined, "cancel deletes nothing")

            page.askDelete("threads", ["t1", "t2"])
            click(root.find(page, "confirmDeleteHere"))
            compare(Messages.lastAsk("deleteThreads"), '["t1","t2"]')
            compare(Messages.lastAsk("deleteThreadsOnPhone"), false, "the PC's own only")
            tryVerify(() => !sheet.visible)

            page.askDelete("threads", ["t3"])
            tryVerify(() => sheet.opened)
            wait(100)
            click(root.find(page, "confirmDeleteOnPhone"))
            compare(Messages.lastAsk("deleteThreads"), '["t3"]')
            compare(Messages.lastAsk("deleteThreadsOnPhone"), true)
            tryVerify(() => !sheet.visible)
        }

        function test_messages_can_be_deleted_on_the_phone_too_when_it_offers_it() {
            Messages.phoneCanDelete = true
            Messages.messages = JSON.stringify(root.messageRows(4))
            Messages.thread = "t1"
            wait(100)
            page.askDelete("messages", ["m1"])
            const sheet = root.find(page, "deleteSheet")
            verify(root.find(page, "confirmDeleteOnPhone").visible)
            tryVerify(() => sheet.opened)
            wait(100)
            click(root.find(page, "confirmDeleteOnPhone"))
            compare(Messages.lastAsk("deleteMessages"), '["m1"]')
            compare(Messages.lastAsk("deleteMessagesOnPhone"), true)
            tryVerify(() => !sheet.visible)
            // A chat read from notifications isn't in the phone's messages: only the PC's.
            Messages.currentIsChat = true
            page.askDelete("messages", ["m2"])
            verify(!root.find(page, "confirmDeleteOnPhone").visible)
            verify(root.find(page, "confirmDelete").visible)
            wait(50)
            click(root.find(page, "confirmDelete"))
            compare(Messages.lastAsk("deleteMessages"), '["m2"]')
            compare(Messages.lastAsk("deleteMessagesOnPhone"), false)
            tryVerify(() => !sheet.visible)
        }

        function test_a_phone_that_cannot_delete_keeps_the_single_pc_only_choice() {
            page.askDelete("threads", ["t1"])
            const sheet = root.find(page, "deleteSheet")
            verify(!root.find(page, "confirmDeleteOnPhone").visible)
            verify(root.find(page, "confirmDelete").visible)
            click(root.find(page, "confirmDelete"))
            compare(Messages.lastAsk("deleteThreadsOnPhone"), false)
            tryVerify(() => !sheet.visible)
        }

        function test_right_click_opens_a_menu_for_that_conversation() {
            click(row(2), Qt.RightButton)
            const menu = root.find(page, "contextMenu")
            verify(menu.opened)
            compare(menu.entries.map(e => e.key).join(), "select,unread,archive,delete")
            page.menuChosen("unread")
            compare(Messages.lastAsk("markThreadsUnread"), '["t2"]')
            menu.close()
            // On one that is part of a selection it's for the whole selection.
            click(row(1), Qt.LeftButton, Qt.ControlModifier)
            click(row(3), Qt.LeftButton, Qt.ControlModifier)
            click(row(3), Qt.RightButton)
            verify(menu.opened)
            compare(menu.entries.map(e => e.key).join(), "unread,archive,delete", "already selecting")
            page.menuChosen("delete")
            compare(page.pendingDelete.ids.join(), "t1,t3")
            root.find(page, "deleteSheet").close()
            menu.close()
        }

        function test_the_open_conversation_has_its_own_menu() {
            Messages.messages = JSON.stringify(root.messageRows(5))
            Messages.thread = "t1"
            wait(80)
            click(root.find(page, "moreButton"))
            const menu = root.find(page, "contextMenu")
            verify(menu.opened)
            compare(menu.entries.map(e => e.key).join(), "select,unread,archive,delete")
            page.menuChosen("unread")
            compare(Messages.lastAsk("markThreadsUnread"), '["t1"]')
            menu.close()
        }

        function test_archive_and_mark_read_from_thread_menu() {
            const rows = root.threadRows(3)
            rows[0].unread = 2
            Messages.threads = JSON.stringify(rows)
            wait(50)
            // Unread conversation offers Mark as read.
            click(row(0), Qt.RightButton)
            const menu = root.find(page, "contextMenu")
            verify(menu.opened)
            compare(menu.entries.map(e => e.key).join(), "select,read,archive,delete")
            page.menuChosen("read")
            compare(Messages.lastAsk("markThreadsRead"), '["t0"]')
            menu.close()
            // Archive from the menu.
            click(row(1), Qt.RightButton)
            verify(menu.opened)
            page.menuChosen("archive")
            compare(Messages.lastAsk("archiveThreads"), '["t1"]')
            menu.close()
        }

        // Archived conversations sit folded above the others: folded, they can't be reached.
        function test_the_archived_section_folds_and_opens() {
            Messages.archivedThreads = JSON.stringify(root.archivedRows(2))
            wait(50)
            const header = root.find(page, "archivedHeader")
            const list = root.find(page, "archivedList")
            verify(header.visible)
            verify(!page.archivedExpanded)
            tryVerify(() => !list.visible, 1000, "folded rows take no focus")
            compare(page.threadOrder.indexOf("a0"), -1)
            compare(page.openThread, null)

            click(header)
            verify(page.archivedExpanded)
            tryVerify(() => list.visible)
            compare(page.threadOrder.slice(0, 3).join(), "a0,a1,t0", "archived first, as they show")

            // By the keyboard too.
            header.forceActiveFocus()
            keyClick(Qt.Key_Space)
            verify(!page.archivedExpanded)
            tryVerify(() => !list.visible)
            keyClick(Qt.Key_Return)
            verify(page.archivedExpanded)
            keyClick(Qt.Key_Enter)
            verify(!page.archivedExpanded)

            // None left: no section.
            Messages.archivedThreads = "[]"
            wait(50)
            verify(!header.visible)
        }

        // Select all and Delete with the section folded: only what can be seen.
        function test_select_all_with_the_archived_section_folded_takes_only_what_shows() {
            Messages.archivedThreads = JSON.stringify(root.archivedRows(2))
            wait(50)
            click(row(0), Qt.LeftButton, Qt.ControlModifier)
            page.forceActiveFocus()
            keyClick(Qt.Key_A, Qt.ControlModifier)
            compare(page.selectedThreads.length, 10)
            verify(page.selectedThreads.every(id => id.charAt(0) === "t"), page.selectedThreads.join())
            click(root.find(page, "deleteSelected"))
            verify(page.pendingDelete.ids.indexOf("a0") < 0 && page.pendingDelete.ids.indexOf("a1") < 0)
            root.find(page, "deleteSheet").close()
            tryVerify(() => !root.find(page, "deleteSheet").visible)
        }

        // Open, Select all and Shift + click follow the order on screen; folding lets go of them.
        function test_selection_follows_the_archived_rows_while_they_show() {
            showArchived()
            click(archivedRow(1), Qt.LeftButton, Qt.ControlModifier)
            click(row(1), Qt.LeftButton, Qt.ShiftModifier)
            compare(page.selectedThreads.join(), "a1,t0,t1")
            page.forceActiveFocus()
            keyClick(Qt.Key_A, Qt.ControlModifier)
            compare(page.selectedThreads.length, 12)
            compare(page.selectedThreads.slice(0, 2).join(), "a0,a1")
            click(root.find(page, "archivedHeader"))
            verify(!page.archivedExpanded)
            compare(page.selectedThreads.length, 10, "folded away, no longer selected")
            verify(page.selectedThreads.indexOf("a0") < 0)
        }

        function test_archived_conversations_are_unarchived_from_the_menu_and_the_bar() {
            showArchived()
            click(archivedRow(0), Qt.RightButton)
            const menu = root.find(page, "contextMenu")
            verify(menu.opened)
            compare(menu.entries.map(e => e.key).join(), "select,unread,unarchive,delete")
            page.menuChosen("unarchive")
            compare(Messages.lastAsk("unarchiveThreads"), '["a0"]')
            menu.close()

            // All archived: the bar offers Unarchive.
            click(archivedRow(0), Qt.LeftButton, Qt.ControlModifier)
            click(archivedRow(1), Qt.LeftButton, Qt.ControlModifier)
            verify(root.find(page, "unarchiveSelected").visible)
            verify(!root.find(page, "archiveSelected").visible)
            // A mix: neither.
            click(row(0), Qt.LeftButton, Qt.ControlModifier)
            verify(!root.find(page, "unarchiveSelected").visible)
            verify(!root.find(page, "archiveSelected").visible)
            click(row(0), Qt.RightButton)
            verify(menu.opened)
            compare(menu.entries.map(e => e.key).join(), "unread,delete")
            menu.close()
            click(row(0), Qt.LeftButton, Qt.ControlModifier)
            verify(root.find(page, "unarchiveSelected").visible)
            // The button just appeared: let the bar lay out before aiming at it.
            waitForRendering(page, 500)
            click(root.find(page, "unarchiveSelected"))
            compare(Messages.lastAsk("unarchiveThreads"), '["a0","a1"]')
            compare(page.selectedThreads.length, 0)

            // None archived: Archive.
            click(row(2), Qt.LeftButton, Qt.ControlModifier)
            verify(root.find(page, "archiveSelected").visible)
            verify(!root.find(page, "unarchiveSelected").visible)
            waitForRendering(page, 500)
            click(root.find(page, "archiveSelected"))
            compare(Messages.lastAsk("archiveThreads"), '["t2"]')
        }

        function test_an_archived_conversation_opens_and_its_menu_unarchives() {
            showArchived()
            click(archivedRow(1))
            compare(Messages.lastAsk("openThread"), "a1")
            verify(page.openThread !== null)
            compare(page.openThread.id, "a1")
            Messages.messages = JSON.stringify(root.messageRows(3))
            wait(80)
            click(root.find(page, "moreButton"))
            const menu = root.find(page, "contextMenu")
            verify(menu.opened)
            compare(menu.entries.map(e => e.key).join(), "select,unread,unarchive,delete")
            page.menuChosen("unarchive")
            compare(Messages.lastAsk("unarchiveThreads"), '["a1"]')
            menu.close()
        }

        // The open conversation is read here, whatever the phone says (read state not synced):
        // its menus offer Mark as unread, as before.
        function test_the_open_conversation_offers_mark_as_unread() {
            const rows = root.threadRows(3)
            rows[1].unread = 2
            Messages.threads = JSON.stringify(rows)
            Messages.messages = JSON.stringify(root.messageRows(3))
            Messages.thread = "t1"
            wait(80)
            const menu = root.find(page, "contextMenu")
            click(root.find(page, "moreButton"))
            verify(menu.opened)
            compare(menu.entries.map(e => e.key).join(), "select,unread,archive,delete")
            menu.close()
            click(row(1), Qt.RightButton)
            verify(menu.opened)
            compare(menu.entries.map(e => e.key).join(), "select,unread,archive,delete", "its row too")
            menu.close()
            // Another conversation the phone calls unread, with a badge: Mark as read.
            click(row(0), Qt.RightButton)
            verify(menu.opened)
            compare(menu.entries.map(e => e.key).join(), "select,unread,archive,delete", "nothing unread")
            menu.close()
            rows[0].unread = 1
            Messages.threads = JSON.stringify(rows)
            wait(50)
            click(row(0), Qt.RightButton)
            verify(menu.opened)
            compare(menu.entries.map(e => e.key).join(), "select,read,archive,delete")
            menu.close()
        }

        function test_messages_are_selected_copied_and_deleted() {
            Messages.messages = JSON.stringify(root.messageRows(8))
            Messages.thread = "t1"
            wait(100)
            click(bubbleOf("m2"), Qt.LeftButton, Qt.ControlModifier)
            compare(page.selectedMessages.join(), "m2")
            click(bubbleOf("m5"), Qt.LeftButton, Qt.ShiftModifier)
            compare(page.selectedMessages.join(), "m2,m3,m4,m5")
            // While selecting, a plain click toggles.
            click(bubbleOf("m3"))
            compare(page.selectedMessages.join(), "m2,m4,m5")

            click(root.find(page, "copySelectedMessages"))
            compare(Messages.lastAsk("copy"), "text 2\ntext 4\ntext 5")
            compare(page.selectedMessages.length, 0)

            click(bubbleOf("m6"), Qt.LeftButton, Qt.ControlModifier)
            keyClick(Qt.Key_Escape)
            compare(page.selectedMessages.length, 0)
            compare(Messages.thread, "t1", "Escape cancels the selection first")

            click(bubbleOf("m1"), Qt.LeftButton, Qt.ControlModifier)
            click(bubbleOf("m7"), Qt.LeftButton, Qt.ControlModifier)
            click(root.find(page, "deleteSelectedMessages"))
            verify(root.find(page, "deleteSheet").opened)
            click(root.find(page, "confirmDelete"))
            compare(Messages.lastAsk("deleteMessages"), '["m1","m7"]')
            compare(Messages.askedDevice, "phone")
            compare(Messages.askedThread, "t1")
        }

        // The attach menu has its own Esc: it closes the menu and nothing else.
        function test_escape_closes_the_attach_menu_only() {
            Messages.messages = JSON.stringify(root.messageRows(4))
            Messages.thread = "t1"
            wait(100)
            page.attachMenuOpen = true
            keyClick(Qt.Key_Escape)
            verify(!page.attachMenuOpen, "the menu closed")
            compare(Messages.thread, "t1", "the conversation stays open")

            click(bubbleOf("m2"), Qt.LeftButton, Qt.ControlModifier)
            page.attachMenuOpen = true
            keyClick(Qt.Key_Escape)
            verify(!page.attachMenuOpen)
            compare(page.selectedMessages.join(), "m2", "the selection stays")
            keyClick(Qt.Key_Escape)
            compare(page.selectedMessages.length, 0)
        }

        // Conversation IDs repeat from phone to phone: what was asked about one
        // phone is dropped when another is shown.
        function test_another_phone_closes_the_menu_and_the_question() {
            click(row(1), Qt.LeftButton, Qt.ControlModifier)
            click(root.find(page, "deleteSelected"))
            const sheet = root.find(page, "deleteSheet")
            verify(sheet.opened)
            page.deviceId = "tablet"
            verify(!sheet.opened, "the question goes")
            compare(page.pendingDelete.ids.length, 0)
            page.confirmDelete()
            compare(Messages.lastAsk("deleteThreads"), undefined, "nothing deleted on either phone")

            click(row(2), Qt.RightButton)
            const menu = root.find(page, "contextMenu")
            verify(menu.opened)
            page.deviceId = "phone"
            verify(!menu.opened, "the menu goes")
        }

        // Asked about messages of one conversation, the question goes with it.
        function test_another_conversation_closes_a_question_about_messages() {
            Messages.messages = JSON.stringify(root.messageRows(4))
            Messages.thread = "t1"
            wait(100)
            click(bubbleOf("m1"), Qt.RightButton)
            page.menuChosen("delete")
            const sheet = root.find(page, "deleteSheet")
            verify(sheet.opened)
            Messages.thread = "t2"
            verify(!sheet.opened)
            page.confirmDelete()
            compare(Messages.lastAsk("deleteMessages"), undefined)
        }

        function test_right_click_on_a_message_opens_its_menu() {
            Messages.messages = JSON.stringify(root.messageRows(4))
            Messages.thread = "t1"
            wait(100)
            click(bubbleOf("m1"), Qt.RightButton)
            const menu = root.find(page, "contextMenu")
            verify(menu.opened)
            compare(menu.entries.map(e => e.key).join(), "select,copy,unread,delete")
            page.menuChosen("copy")
            compare(Messages.lastAsk("copy"), "text 1")
            menu.close()
        }

        function test_a_conversation_marked_unread_is_left_for_the_list() {
            Messages.messages = JSON.stringify(root.messageRows(4))
            Messages.thread = "t1"
            wait(100)
            click(bubbleOf("m1"), Qt.RightButton)
            page.menuChosen("unread")
            compare(Messages.lastAsk("markMessagesUnread"), JSON.stringify(["m1"]))
            root.find(page, "contextMenu").close()
        }

        // The entry of an open menu, by its key, to click it as a user does.
        function menuEntry(key) {
            const menu = root.find(page, "contextMenu")
            const walk = (item) => {
                if (item.modelData && item.modelData.key === key && item.width > 0)
                    return item
                for (let i = 0; i < item.children.length; i++) {
                    const found = walk(item.children[i])
                    if (found)
                        return found
                }
                return null
            }
            return walk(menu)
        }

        // Oldest first: a picture message in the middle.
        function pictureMessages() {
            const rows = root.messageRows(3)
            rows[1].images = ["file:///cache/sms-part-9.jpg"]
            rows[1].body = ""
            return rows
        }

        // Right-click on the picture of a message, then a click on a menu entry: the entry's
        // action and nothing else, in particular not the picture opening.
        function chooseOnPicture(key, rows) {
            Messages.messages = JSON.stringify(rows || pictureMessages())
            Messages.thread = "t1"
            wait(100)
            const sheet = root.find(page, "imageSheet")
            const picture = bubbleOf("m1")
            verify(picture !== null)
            // On the picture: the first message of the day has no separator, so it is at the top.
            mouseClick(picture, 90, 90, Qt.RightButton)
            const menu = root.find(page, "contextMenu")
            verify(menu.opened, "the menu opens on a right-click")
            verify(!sheet.opened, "a right-click doesn't open the picture")
            // Laid out: the entries are stacked by the next frame.
            wait(50)
            const entry = menuEntry(key)
            verify(entry !== null, key)
            click(entry)
            tryVerify(() => !menu.opened, 1000, key + " closes the menu")
            wait(50)
            verify(!sheet.opened, key + " must not open the picture")
        }

        function test_select_on_a_picture_message_only_selects() {
            chooseOnPicture("select")
            compare(page.selectedMessages.join(), "m1")
            click(root.find(page, "cancelMessageSelection"))
            compare(page.selectedMessages.length, 0)
        }

        function test_mark_unread_on_a_picture_message_only_marks_unread() {
            chooseOnPicture("unread")
            compare(Messages.lastAsk("markMessagesUnread"), JSON.stringify(["m1"]))
        }

        function test_delete_on_a_picture_message_only_asks_to_delete() {
            chooseOnPicture("delete")
            verify(root.find(page, "deleteSheet").opened)
            compare(page.pendingDelete.ids.join(), "m1")
            root.find(page, "deleteSheet").close()
        }

        function test_copy_on_a_picture_message_with_text_only_copies() {
            const rows = pictureMessages()
            rows[1].body = "look"
            chooseOnPicture("copy", rows)
            compare(Messages.lastAsk("copy"), "look")
        }

        function test_a_click_outside_the_menu_only_closes_it() {
            Messages.messages = JSON.stringify(pictureMessages())
            Messages.thread = "t1"
            wait(100)
            const picture = bubbleOf("m1")
            mouseClick(picture, 90, 90, Qt.RightButton)
            const menu = root.find(page, "contextMenu")
            verify(menu.opened)
            wait(50)
            // On the picture again, away from the menu.
            const entry = menuEntry("select")
            const away = picture.mapFromItem(entry, 0, 0).x > 150 ? 40 : 240
            mouseClick(picture, away, 60)
            tryVerify(() => !menu.opened)
            wait(50)
            verify(!root.find(page, "imageSheet").opened, "the click that closes the menu opens nothing")
        }

        // The photo of a conversation in the list: a menu entry over it doesn't open it.
        function test_a_menu_entry_over_a_conversations_photo_does_not_open_it() {
            const rows = root.threadRows(10)
            rows[2].photo = "file:///cache/photo.jpg"
            Messages.threads = JSON.stringify(rows)
            wait(50)
            const r = row(2)
            mouseClick(r, 28, r.height / 2, Qt.RightButton)
            const menu = root.find(page, "contextMenu")
            verify(menu.opened)
            wait(50)
            click(menuEntry("select"))
            tryVerify(() => !menu.opened)
            wait(50)
            compare(Messages.lastAsk("openThread"), undefined, "choosing doesn't open the conversation")
            compare(page.selectedThreads.join(), "t2")
        }

        function test_a_picture_can_be_copied_saved_and_shared() {
            const sheet = root.find(page, "imageSheet")
            sheet.openFor("file:///cache/sms-part-1.jpg")
            verify(sheet.opened)
            click(root.find(page, "copyImage"))
            compare(Messages.lastAsk("copyImage"), "file:///cache/sms-part-1.jpg")
            verify(root.find(page, "saveImage").visible)
            // Where there's a share sheet: Windows and macOS only.
            const share = root.find(page, "shareImage")
            compare(share.visible, Qt.platform.os === "windows" || Qt.platform.os === "osx")
            if (share.visible) {
                click(share)
                compare(Messages.lastAsk("shareImage"), "file:///cache/sms-part-1.jpg")
            }
            sheet.close()
        }

        function test_mark_all_read_button_respects_unread_state_and_filter() {
            const btn = root.find(page, "markAllReadButton")
            verify(btn !== null)
            verify(!btn.enabled, "disabled when no conversation has unread messages")

            const rows = root.threadRows(3)
            rows[1].unread = 3
            Messages.threads = JSON.stringify(rows)
            wait(50)
            verify(btn.enabled)
            compare(btn.label, "Mark all as read")
            click(btn)
            compare(Messages.lastAsk("markAllRead"), "")
            compare(Messages.askedDevice, "phone")

            Messages.appFilter = "sms"
            compare(btn.label, "Mark all SMS conversations as read")
            click(btn)
            compare(Messages.lastAsk("markAllRead"), "sms")

            Messages.availableApps = JSON.stringify([
                { key: "", label: "All" },
                { key: "sms", label: "SMS" },
                { key: "com.whatsapp", label: "WhatsApp" }
            ])
            Messages.appFilter = "com.whatsapp"
            compare(btn.label, "Mark all WhatsApp conversations as read")
            click(btn)
            compare(Messages.lastAsk("markAllRead"), "com.whatsapp")
        }

        function test_mark_all_read_is_dimmed_when_it_would_change_nothing() {
            const btn = root.find(page, "markAllReadButton")
            const rows = root.threadRows(3)
            // Unread on the phone but already seen: bold, no badge. Without syncing the read
            // state, Mark all as read can't change it.
            rows[1].unread = 3
            rows[1].fresh = 0
            Messages.threads = JSON.stringify(rows)
            wait(50)
            verify(!btn.enabled)
            Preferences.markReadOnPhone = true
            verify(btn.enabled, "synced: the phone is asked to mark it read")
            Preferences.markReadOnPhone = false
            // Marked unread here: Mark all as read clears it.
            rows[1].markedUnread = true
            Messages.threads = JSON.stringify(rows)
            wait(50)
            verify(btn.enabled)
            // A badge.
            rows[1].markedUnread = false
            rows[1].fresh = 2
            Messages.threads = JSON.stringify(rows)
            wait(50)
            verify(btn.enabled)
        }
    }
}
