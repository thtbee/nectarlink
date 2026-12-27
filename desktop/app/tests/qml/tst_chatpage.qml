// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Single-note deletion and right-click menus on the Chat page (#1302):
// right-clicking a note opens its menu (Copy, Edit when writable, Delete),
// choosing Delete opens the confirmation sheet, and confirming removes only
// that note (cancelling leaves it alone). While the device is away, notes and
// files wait in the chat (#698).
Item {
    id: root
    width: 900
    height: 600

    ChatPage {
        id: page
        anchors.fill: parent
        deviceId: "phone-1"
        deviceName: "Pixel 9"
    }

    function addNote(entryId, noteId, text, incoming, ts, prevTs) {
        ChatModel.addRow({
            entryId: entryId, kind: "note", noteId: noteId, text: text,
            incoming: incoming, timestamp: ts, prevTimestamp: prevTs,
            title: "", size: "", thumbUrl: "", itemCount: 1,
            canOpen: false, canShowInFolder: false, media: "", mediaUrl: ""
        })
    }

    function addWaitingNote(entryId, noteId, text, state, ts) {
        ChatModel.addRow({
            entryId: entryId, kind: "note", noteId: noteId, text: text,
            incoming: false, timestamp: ts, prevTimestamp: 0,
            title: "", size: "", thumbUrl: "", itemCount: 1,
            canOpen: false, canShowInFolder: false, media: "", mediaUrl: "", noteState: state
        })
    }

    function addQueued(queueId, names, state, ts) {
        ChatModel.addRow({
            entryId: "-1", kind: "file", noteId: "", text: "",
            incoming: false, timestamp: ts, prevTimestamp: 0,
            title: names[0], size: "2 KB", thumbUrl: "", itemCount: names.length,
            canOpen: false, canShowInFolder: false, media: "", mediaUrl: "",
            queueId: queueId, queueState: state, progress: 0, reason: "",
            files: JSON.stringify(names.length > 1 && state !== "sending" ? names : []), fileCount: names.length
        })
    }

    function addFile(entryId, title, incoming, canOpen, canShowInFolder, ts, prevTs) {
        ChatModel.addRow({
            entryId: entryId, kind: "file", noteId: "", text: "",
            incoming: incoming, timestamp: ts, prevTimestamp: prevTs,
            title: title, size: "2 KB", thumbUrl: "", itemCount: 1,
            canOpen: canOpen, canShowInFolder: canShowInFolder, media: "", mediaUrl: ""
        })
    }

    TestCase {
        name: "ChatPage"
        when: windowShown

        function init() {
            ChatModel.reset()
            Messages.asked = []
            TransferList.queueCalls = []
            page.deviceId = ""
            Messages.chatDrafts = ({})
            page.deviceId = "phone-1"
            page.deviceName = "Pixel 9"
            ChatModel.deviceName = "Pixel 9"
            ChatModel.online = true
            ChatModel.supported = true
            const sheet = findChild(page, "deleteNoteSheet")
            const menu = findChild(page, "chatContextMenu")
            if (menu.opened)
                menu.close()
            if (sheet.opened)
                sheet.close()
            tryVerify(() => !sheet.visible && !menu.visible)
            // The list drops the last test's rows when it's next laid out: until then row 0 is
            // one of them, and a click lands on it.
            findChild(page, "chatNoteList").forceLayout()
            tryVerify(() => rowAt(0) === null)
        }

        function rowAt(index) {
            const list = findChild(page, "chatNoteList")
            return list.itemAtIndex(index)
        }

        function bubbleAt(index) {
            const row = rowAt(index)
            return row ? findChild(row, "bubble") : null
        }

        function test_a_chat_isnt_called_empty_before_it_was_read() {
            const empty = findChild(page, "chatEmpty")
            verify(empty.visible)
            ChatModel.loading = true
            verify(!empty.visible)
            ChatModel.loading = false
            verify(empty.visible)
        }

        function test_right_click_menu_deletes_only_the_chosen_note() {
            root.addNote("1", "n1", "First note", false, 1700000000, 0)
            root.addNote("2", "n2", "Second note", true, 1700000060, 1700000000)
            tryVerify(() => bubbleAt(0) !== null && bubbleAt(1) !== null)

            // Right-click our own note: Copy, Edit, separator, Delete.
            const firstBubble = bubbleAt(0)
            verify(firstBubble !== null)
            mouseClick(firstBubble, firstBubble.width / 2, firstBubble.height / 2, Qt.RightButton)

            const menu = findChild(page, "chatContextMenu")
            tryVerify(() => menu.opened)
            const keys = menu.entries.filter((e) => !e.separator).map((e) => e.key)
            compare(keys, ["copy", "edit", "delete"])

            // Choose Delete: confirmation sheet opens.
            menu.chosen("delete")
            menu.close()
            const sheet = findChild(page, "deleteNoteSheet")
            tryVerify(() => sheet.opened)
            compare(sheet.noteId, "n1")

            // Confirm: only n1 is deleted; n2 stays.
            findChild(page, "confirmDeleteNote").clicked()
            tryVerify(() => !sheet.opened)
            compare(ChatModel.asked.length, 1)
            compare(ChatModel.asked[0][0], "remove")
            compare(ChatModel.asked[0][1], "n1")
            compare(ChatModel.count, 1)
            compare(ChatModel.get(0).noteId, "n2")
        }

        function test_incoming_note_context_menu_omits_edit_and_cancel_keeps_note() {
            root.addNote("1", "n1", "From phone", true, 1700000000, 0)
            tryVerify(() => bubbleAt(0) !== null)

            const bubble = bubbleAt(0)
            mouseClick(bubble, bubble.width / 2, bubble.height / 2, Qt.RightButton)

            const menu = findChild(page, "chatContextMenu")
            tryVerify(() => menu.opened)
            const keys = menu.entries.filter((e) => !e.separator).map((e) => e.key)
            compare(keys, ["copy", "delete"])

            menu.chosen("delete")
            menu.close()
            const sheet = findChild(page, "deleteNoteSheet")
            tryVerify(() => sheet.opened)
            findChild(page, "cancelDeleteNote").clicked()
            tryVerify(() => !sheet.opened)
            compare(ChatModel.asked.length, 0)
            compare(ChatModel.count, 1)
        }

        function test_deleting_the_note_being_edited_stops_editing() {
            root.addNote("1", "n1", "Draft edit", false, 1700000000, 0)
            tryVerify(() => bubbleAt(0) !== null)

            page.startEditing("n1", "Draft edit")
            compare(page.editingId, "n1")

            findChild(rowAt(0), "deleteButton").clicked()
            const sheet = findChild(page, "deleteNoteSheet")
            tryVerify(() => sheet.opened)
            findChild(page, "confirmDeleteNote").clicked()
            tryVerify(() => !sheet.opened)
            compare(page.editingId, "")
            compare(ChatModel.count, 0)
        }

        function box() { return findChild(page, "chatInput") }

        function test_each_device_keeps_its_own_draft() {
            box().text = "for the first"
            page.deviceId = "phone-2"
            compare(box().text, "")
            box().text = "for the second"
            page.deviceId = "phone-1"
            compare(box().text, "for the first")
            page.deviceId = "phone-2"
            compare(box().text, "for the second")
        }

        function test_a_failed_note_goes_back_to_its_own_device() {
            box().text = "hello"
            page.submit()
            compare(box().text, "")
            page.deviceId = "phone-2"
            box().text = "something else"
            ChatModel.sendFailed("phone-1", "hello")
            compare(box().text, "something else")
            page.deviceId = "phone-1"
            compare(box().text, "hello")
            // What was typed since comes after it.
            page.submit()
            box().text = "and this"
            ChatModel.sendFailed("phone-1", "hello")
            compare(box().text, "hello\nand this")
        }

        function test_a_note_can_be_written_while_the_device_is_away() {
            const line = findChild(page, "waitLine")
            tryCompare(line, "height", 0, 1000)
            ChatModel.online = false
            tryVerify(() => line.height > 0 && line.opacity === 1, 1000, "it says that notes wait")
            verify(!box().readOnly)
            box().text = "for later"
            page.submit()
            compare(ChatModel.asked, [["send", "for later", ""]])
            compare(box().text, "")
            // An app that takes no notes gets none, and nothing is said to wait.
            ChatModel.supported = false
            verify(box().readOnly)
            tryCompare(line, "height", 0, 1000)
        }

        function test_only_a_note_that_waits_can_be_changed_while_the_device_is_away() {
            root.addNote("1", "n1", "It has this", false, 1700000000, 0)
            root.addWaitingNote("2", "n2", "It waits", "waiting", 1700000060)
            ChatModel.online = false
            tryVerify(() => bubbleAt(0) !== null && bubbleAt(1) !== null)
            verify(!findChild(rowAt(0), "editButton").visible)
            verify(findChild(rowAt(1), "editButton").visible)

            findChild(rowAt(1), "editButton").clicked()
            box().text = "It waits, changed"
            page.submit()
            compare(ChatModel.asked, [["edit", "n2", "It waits, changed"]])

            // Begun while connected, and the device went away: only this PC's copy would change.
            ChatModel.online = true
            page.startEditing("n1", "It has this", "")
            ChatModel.online = false
            box().text = "changed"
            page.submit()
            compare(ChatModel.asked.length, 1)
            compare(page.editingId, "n1", "what was typed isn't lost")
            page.stopEditing()
        }

        function test_a_note_that_couldnt_be_sent_offers_to_try_again() {
            root.addWaitingNote("1", "n1", "Hello?", "failed", 1700000000)
            tryVerify(() => bubbleAt(0) !== null)
            const bubble = bubbleAt(0)
            mouseClick(bubble, bubble.width / 2, bubble.height / 2, Qt.RightButton)
            const menu = findChild(page, "chatContextMenu")
            tryVerify(() => menu.opened)
            compare(menu.entries.filter((e) => !e.separator).map((e) => e.key), ["copy", "retry", "edit", "delete"])
            menu.chosen("retry")
            menu.close()
            compare(ChatModel.asked, [["retryNote", "n1", ""]])
        }

        function test_waiting_files_are_cancelled_together_or_one_by_one() {
            root.addQueued("q1", ["a.pdf", "b.pdf"], "waiting", 1700000000)
            tryVerify(() => bubbleAt(0) !== null)
            tryVerify(() => findChild(rowAt(0), "cancelFile1") !== null)
            findChild(rowAt(0), "cancelFile1").clicked()
            compare(ChatModel.asked, [["cancelQueuedFile", "q1", "1:b.pdf"]])
            findChild(rowAt(0), "cancelButton").clicked()
            compare(TransferList.queueCalls, [{ name: "cancelQueueItem", args: ["q1"] }])
        }

        function test_files_that_wait_have_a_menu_of_their_own() {
            root.addQueued("q1", ["a.pdf"], "failed", 1700000000)
            tryVerify(() => bubbleAt(0) !== null)
            const bubble = bubbleAt(0)
            mouseClick(bubble, bubble.width / 2, bubble.height / 2, Qt.RightButton)
            const menu = findChild(page, "chatContextMenu")
            tryVerify(() => menu.opened)
            compare(menu.entries.filter((e) => !e.separator).map((e) => e.key), ["retry", "cancel"])
            menu.chosen("retry")
            menu.close()
            compare(TransferList.queueCalls, [{ name: "retryQueueItem", args: ["q1"] }])
        }

        function test_changing_a_note_keeps_the_new_one() {
            box().text = "half a note"
            page.startEditing("n1", "Old text")
            compare(box().text, "Old text")
            ChatModel.sendFailed("phone-1", "lost")
            compare(box().text, "Old text", "not into the note being changed")
            page.submit()
            compare(box().text, "lost\nhalf a note")
        }

        function test_switching_device_closes_delete_sheet_and_menu() {
            root.addNote("1", "n1", "Hello", false, 1700000000, 0)
            tryVerify(() => bubbleAt(0) !== null)

            findChild(rowAt(0), "deleteButton").clicked()
            const sheet = findChild(page, "deleteNoteSheet")
            tryVerify(() => sheet.opened)

            page.deviceId = "phone-2"
            tryVerify(() => !sheet.opened)
        }

        function test_attachment_context_menu_offers_available_actions() {
            root.addFile("9", "notes.pdf", false, true, true, 1700000000, 0)
            tryVerify(() => bubbleAt(0) !== null)

            const bubble = bubbleAt(0)
            mouseClick(bubble, bubble.width / 2, bubble.height / 2, Qt.RightButton)

            const menu = findChild(page, "chatContextMenu")
            tryVerify(() => menu.opened)
            const keys = menu.entries.filter((e) => !e.separator).map((e) => e.key)
            compare(keys, ["open", "folder", "removeAttachment"])

            menu.chosen("removeAttachment")
            menu.close()
            compare(ChatModel.asked.length, 1)
            compare(ChatModel.asked[0][0], "removeAttachment")
            compare(ChatModel.asked[0][1], "9")
        }
    }
}
