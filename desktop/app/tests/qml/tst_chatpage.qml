// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// Single-note deletion and right-click menus on the Chat page (#1302):
// right-clicking a note opens its menu (Copy, Edit when writable, Delete),
// choosing Delete opens the confirmation sheet, and confirming removes only
// that note (cancelling leaves it alone).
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
        }

        function rowAt(index) {
            const list = findChild(page, "chatNoteList")
            return list.itemAtIndex(index)
        }

        function bubbleAt(index) {
            const row = rowAt(index)
            return row ? findChild(row, "bubble") : null
        }

        // Unloaded and built again (PageHost): what was typed comes back for
        // the same phone only, and never over what's been typed since.
        function test_an_unloaded_page_gets_its_draft_back() {
            page.deviceId = "phone-2"
            page.deviceId = "phone-1"
            compare(page.saveState(), { device: "phone-1", draft: "" })
            page.restoreState({ device: "phone-1", draft: "half a note" })
            compare(page.saveState().draft, "half a note")
            page.restoreState({ device: "phone-1", draft: "older" })
            compare(page.saveState().draft, "half a note", "what's typed since stays")
            page.deviceId = "phone-2"
            page.restoreState({ device: "phone-1", draft: "for the other phone" })
            compare(page.saveState().draft, "", "never in another phone's box")
        }

        function test_a_note_being_changed_keeps_the_page() {
            verify(!page.keepLoaded())
            page.startEditing("n1", "first")
            verify(page.keepLoaded())
            page.stopEditing()
            verify(!page.keepLoaded())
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
