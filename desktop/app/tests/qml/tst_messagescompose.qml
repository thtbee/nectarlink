// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Composing a new SMS lets you add and remove multiple recipients (#720) and
// sends all of them through Messages.sendTo.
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
        if (!item) return null
        if (item.objectName === name) return item
        const kids = item.children || []
        for (let i = 0; i < kids.length; i++) {
            const hit = find(kids[i], name)
            if (hit) return hit
        }
        return null
    }

    Window {
        id: otherWindow
        // Its own, as another app's is: a window that belongs to this one leaves this one active.
        transientParent: null
        width: 200
        height: 100
    }

    TestCase {
        name: "MessagesCompose"
        when: windowShown

        function init() {
            Messages.status = "ready"
            Messages.threads = "[]"
            Messages.thread = ""
            Messages.messages = "[]"
            Messages.composeTo = ""
            Messages.composeName = ""
            Messages.composeBody = ""
            Messages.device = ""
            Messages.canGroup = true
            Messages.asked = []
            PhoneCall.contacts = JSON.stringify([
                { name: "Alice", numbers: [{ number: "+15550100", label: "Mobile" }] },
                { name: "Bob", numbers: [{ number: "+15550101", label: "Work" }] }
            ])
            Messages.arrived = 0
            Messages.sends = true
            Messages.sent = []
            page.closeChat()
            root.find(page, "composeBodyInput").text = ""
            Messages.kept = "[]"
            page.seenKept = 0
            Messages.asked = []
        }

        // Letters such as those of Arabic and Persian reach below their line.
        function test_the_box_has_room_below_the_line_in_arabic_and_persian() {
            const input = root.find(page, "composeBodyInput")
            const scroll = input.parent.parent
            input.text = "x"
            compare(scroll.height, input.contentHeight)
            for (const language of ["ar", "fa"]) {
                Preferences.uiLanguage = language
                verify(scroll.height >= input.contentHeight + 0.21 * input.font.pixelSize, language)
                compare(scroll.contentHeight, scroll.height, "nothing to scroll")
            }
            Preferences.uiLanguage = "en"
            input.text = ""
        }

        // No colour of a box that's typed in while another window is in front (#1917): Qt takes the focus
        // from the box then, and gives it back with the window.
        function test_the_box_is_quiet_while_another_window_is_in_front() {
            const input = root.find(page, "composeBodyInput")
            let box = input
            while (box && !(box.border && box.border.width > 0))
                box = box.parent
            verify(box)
            root.Window.window.requestActivate()
            tryVerify(() => root.Window.active)
            input.forceActiveFocus()
            compare(box.border.width, 2)
            verify(Qt.colorEqual(box.border.color, Theme.primary))
            try {
                otherWindow.show()
                otherWindow.requestActivate()
                tryVerify(() => !root.Window.active)
                verify(!input.activeFocus)
                compare(box.border.width, 1)
                verify(Qt.colorEqual(box.border.color, Theme.outlineVariant))
            } finally {
                otherWindow.close()
                root.Window.window.requestActivate()
            }
            tryVerify(() => root.Window.active)
            tryVerify(() => input.activeFocus, 1000, "typing goes on where it was")
            compare(box.border.width, 2)
        }

        function kept(id, to, name, body, state) {
            return JSON.stringify([{ id: id, to: to, name: name, body: body, attachment: false, state: state }])
        }

        // Alice's text fails, or goes out, while Bob's is being written.
        function test_a_late_answer_leaves_what_is_being_written_alone() {
            Messages.device = "phone"
            const bodyField = root.find(page, "composeBodyInput")
            page.startNew()
            page.addRecipient("+15550100", "Alice")
            bodyField.text = "For Alice"
            waitForRendering(page, 500)
            mouseClick(root.find(page, "composeSendButton"))
            compare(Messages.sent.join("|"), "phone|+15550100|For Alice")

            page.startNew()
            page.addRecipient("+15550101", "Bob")
            bodyField.text = "For Bob"

            // It failed: listed as not sent, and nothing moves.
            Messages.kept = kept(1, "+15550100", "Alice", "For Alice", "failed")
            verify(page.composing)
            compare(page.composeRecipients.length, 1)
            compare(page.composeRecipients[0].number, "+15550101")
            compare(bodyField.text, "For Bob")
            tryVerify(() => root.find(page, "keptText_1") !== null)

            // It went out, and its conversation is listed: not opened over Bob's.
            Messages.arrived = 7
            compare(Messages.lastAsk("dropArrived"), 7)
            compare(Messages.lastAsk("openArrived"), undefined)

            waitForRendering(page, 500)
            mouseClick(root.find(page, "composeSendButton"))
            compare(Messages.sent.join("|"), "phone|+15550101|For Bob")

            // Its text is still Alice's, and a click goes on with it.
            page.resumeKept(1)
            compare(page.composeRecipients.length, 1)
            compare(page.composeRecipients[0].number, "+15550100")
            compare(page.composeRecipients[0].name, "Alice")
            compare(bodyField.text, "For Alice")
        }

        // Someone picked, nothing typed yet: that counts too.
        function test_a_late_conversation_does_not_replace_who_was_picked() {
            page.startNew()
            page.addRecipient("+15550101", "Bob")
            Messages.arrived = 3
            compare(Messages.lastAsk("dropArrived"), 3)
            compare(Messages.lastAsk("openArrived"), undefined)

            // Started for Alice from Calls, then changed to Bob.
            page.closeChat()
            Messages.composeTo = "+15550100"
            compare(page.composeRecipients[0].number, "+15550100")
            page.removeRecipient(0)
            Messages.arrived = 4
            compare(Messages.lastAsk("dropArrived"), 4)
            compare(Messages.lastAsk("openArrived"), undefined)
        }

        function test_a_conversation_waited_for_opens_when_nothing_is_written() {
            Messages.arrived = 5
            compare(Messages.lastAsk("openArrived"), 5)
            // Started for Alice from Calls: her own conversation takes the new message's place.
            Messages.composeTo = "+15550100"
            Messages.arrived = 6
            compare(Messages.lastAsk("openArrived"), 6)
            // Not once there's text for her.
            root.find(page, "composeBodyInput").text = "Hi"
            Messages.arrived = 8
            compare(Messages.lastAsk("dropArrived"), 8)
        }

        function test_a_failed_text_comes_back_to_a_free_box_once() {
            Messages.device = "phone"
            const bodyField = root.find(page, "composeBodyInput")
            Messages.kept = kept(1, "+15550100", "Alice", "For Alice", "failed")
            verify(page.composing)
            compare(page.composeRecipients[0].number, "+15550100")
            compare(bodyField.text, "For Alice")
            compare(Messages.kept, "[]")
            // Left unsent, it's a draft to her: a new message starts empty.
            page.startNew()
            compare(bodyField.text, "")
            compare(page.composeRecipients.length, 0)
            compare(Messages.lastAsk("keepDraft"), "+15550100: For Alice")
        }

        // One that may have gone out isn't put back in the box, ready to go out twice.
        function test_a_text_that_may_have_gone_out_stays_in_the_list() {
            Messages.device = "phone"
            Messages.kept = kept(1, "+15550100", "Alice", "For Alice", "unsure")
            verify(!page.composing)
            compare(root.find(page, "composeBodyInput").text, "")
            tryVerify(() => root.find(page, "keptText_1") !== null)
        }

        // Going to another page and back doesn't put the first person back.
        function test_who_a_message_started_with_is_not_put_back() {
            const bodyField = root.find(page, "composeBodyInput")
            Messages.composeTo = "+15550100"
            page.removeRecipient(0)
            page.addRecipient("+15550101", "Bob")
            bodyField.text = "For Bob"
            page.active = false
            page.active = true
            compare(page.composeRecipients.length, 1)
            compare(page.composeRecipients[0].number, "+15550101")
            compare(bodyField.text, "For Bob")
        }

        // A message for Alice asked for from Calls while Bob's is being written.
        function test_a_message_for_someone_else_sets_the_text_aside() {
            const bodyField = root.find(page, "composeBodyInput")
            page.startNew()
            page.addRecipient("+15550101", "Bob")
            bodyField.text = "For Bob"
            Messages.composeTo = "+15550100"
            compare(page.composeRecipients[0].number, "+15550100")
            compare(bodyField.text, "")
            compare(Messages.lastAsk("keepDraft"), "+15550101: For Bob")

            // The same when a conversation is opened.
            bodyField.text = "For Alice"
            Messages.thread = "t9"
            compare(Messages.lastAsk("keepDraft"), "+15550100: For Alice")
            compare(bodyField.text, "")
            verify(!page.composing)
        }

        function test_a_text_that_is_not_taken_stays_in_the_box() {
            const bodyField = root.find(page, "composeBodyInput")
            page.startNew()
            page.addRecipient("+15550101", "Bob")
            bodyField.text = "For Bob"
            Messages.sends = false
            waitForRendering(page, 500)
            mouseClick(root.find(page, "composeSendButton"))
            compare(bodyField.text, "For Bob")
            compare(page.composeRecipients.length, 1)
            compare(Messages.sent.length, 0)
        }

        function test_a_links_text_is_not_for_someone_else() {
            const bodyField = root.find(page, "composeBodyInput")
            Messages.device = "phone"
            Messages.composeTo = "+15550100"
            page.removeRecipient(0)
            page.addRecipient("+15550101", "Bob")
            Messages.composeBody = "See you at 6"
            compare(bodyField.text, "")
            compare(Messages.composeBody, "")
        }

        function test_add_multiple_recipients_via_plus_comma_and_suggestions_then_send() {
            page.startNew()
            compare(page.composing, true)
            waitForRendering(page, 500)

            const toField = root.find(page, "toField")
            const addBtn = root.find(page, "addRecipientButton")
            const bodyField = root.find(page, "composeBodyInput")
            const sendBtn = root.find(page, "composeSendButton")
            verify(toField && addBtn && bodyField && sendBtn)

            // Search for Alice and pick her via the + button (resolves contact match).
            toField.text = "Ali"
            compare(page.recipientMatches.length, 1)
            waitForRendering(addBtn, 500)
            mouseClick(addBtn)
            compare(page.composeRecipients.length, 1)
            compare(page.composeRecipients[0].number, "+15550100")
            compare(page.composeRecipients[0].name, "Alice")
            compare(toField.text, "")

            // Already-added recipient is filtered out of suggestions.
            toField.text = "Ali"
            compare(page.recipientMatches.length, 0)
            toField.text = ""

            // Typing a comma commits the number as a chip too.
            toField.text = "+15550101, "
            compare(page.composeRecipients.length, 2)
            compare(page.composeRecipients[1].number, "+15550101")
            compare(toField.text, "")

            // Remove the first chip via its remove button, then re-add another with +.
            waitForRendering(page, 500)
            const rmBtn = root.find(page, "removeRecipientBtn_0")
            tryVerify(() => rmBtn !== null && rmBtn.visible && rmBtn.width > 0)
            waitForRendering(rmBtn, 500)
            mouseClick(rmBtn)
            compare(page.composeRecipients.length, 1)
            compare(page.composeRecipients[0].number, "+15550101")

            toField.text = "+15550102"
            waitForRendering(addBtn, 500)
            mouseClick(addBtn)
            compare(page.composeRecipients.length, 2)

            // Send with both recipients as chips and verify Messages.sendTo payload.
            bodyField.text = "Meet at 5"
            waitForRendering(sendBtn, 500)
            mouseClick(sendBtn)
            compare(Messages.lastAsk("sendTo"), "+15550101, +15550102")
            compare(page.composeRecipients.length, 0)
            compare(page.composing, false)
        }

        function test_backspace_removes_last_chip_and_pending_input_joins_on_send() {
            page.startNew()
            waitForRendering(page, 500)
            const toField = root.find(page, "toField")
            const bodyField = root.find(page, "composeBodyInput")
            const sendBtn = root.find(page, "composeSendButton")
            verify(toField && bodyField && sendBtn)

            page.addRecipient("+15550100", "Alice")
            page.addRecipient("+15550101", "")
            compare(page.composeRecipients.length, 2)

            toField.forceActiveFocus()
            tryVerify(() => toField.activeFocus)
            waitForRendering(toField, 500)
            keyClick(Qt.Key_Backspace)
            compare(page.composeRecipients.length, 1)
            compare(page.composeRecipients[0].number, "+15550100")

            // Leave a second number typed (not yet committed as a chip) and hit Send.
            toField.text = "+15550109"
            bodyField.text = "Hey all"
            waitForRendering(sendBtn, 500)
            mouseClick(sendBtn)
            compare(Messages.lastAsk("sendTo"), "+15550100, +15550109")
        }

        // Off to Calls for a number, and back.
        function test_an_unsent_message_keeps_its_people_when_the_page_changes() {
            page.startNew()
            page.addRecipient("+15550100", "Alice")
            page.active = false
            page.active = true
            verify(page.composing)
            compare(page.composeRecipients.length, 1)
            page.closeChat()
            page.startNew()
            page.active = false
            page.active = true
            verify(!page.composing, "an empty one closes")
        }

        // The page fades out after it stops being the current one: what's in it
        // doesn't change until then.
        function test_a_conversation_closes_once_the_page_cant_be_seen() {
            Messages.thread = "t1"
            page.gone = false
            page.active = false
            compare(Messages.thread, "t1", "still on screen")
            page.gone = true
            compare(Messages.thread, "")
            // Back before it was gone, it's as it was.
            page.active = true
            page.gone = false
            Messages.thread = "t2"
            page.active = false
            page.active = true
            compare(Messages.thread, "t2")
            Messages.thread = ""
            page.gone = Qt.binding(() => !page.active)
        }

        // A list that's there is read again after the switch, an empty one at once.
        function test_the_list_is_read_again_once_the_switch_is_over() {
            Messages.device = "phone"
            page.active = false
            page.settled = false
            Messages.asked = []
            page.active = true
            compare(Messages.lastAsk("open"), "phone", "nothing to show yet: at once")
            page.active = false
            Messages.threads = JSON.stringify([{ id: "t1", title: "Alice", addresses: "+15550100", snippet: "Hi", date: 1, unread: 0, photo: "" }])
            Messages.asked = []
            page.active = true
            compare(Messages.lastAsk("open"), undefined, "not in the fade")
            page.settled = true
            compare(Messages.lastAsk("open"), "phone")
            page.settled = Qt.binding(() => page.active)
        }

        function test_compose_to_populates_one_or_multiple_chips() {
            Messages.composeName = "Alice"
            Messages.composeTo = "+15550100"
            compare(page.composeRecipients.length, 1)
            compare(page.composeRecipients[0].name, "Alice")
            compare(page.composeRecipients[0].number, "+15550100")

            Messages.composeName = ""
            Messages.composeTo = "+15550100, +15550101"
            compare(page.composeRecipients.length, 2)
            compare(page.composeRecipients[0].number, "+15550100")
            compare(page.composeRecipients[1].number, "+15550101")
        }
        function test_one_person_when_the_phone_cannot_send_group_texts() {
            Messages.canGroup = false
            page.startNew()
            waitForRendering(page, 500)
            const toField = root.find(page, "toField")
            const bodyField = root.find(page, "composeBodyInput")
            const sendBtn = root.find(page, "composeSendButton")
            verify(toField && bodyField && sendBtn)

            verify(page.addRecipient("+15550100", "Alice"))
            verify(!page.addRecipient("+15550101", ""), "a second person needs group texts")
            compare(page.composeRecipients.length, 1)
            verify(toField.readOnly)

            // A number typed before the phone's limit was known stays typed and blocks Send.
            toField.text = "+15550109"
            verify(!toField.readOnly)
            page.commitRecipientInput()
            compare(toField.text, "+15550109")
            compare(page.composeRecipients.length, 1)
            bodyField.text = "Hey"
            verify(!sendBtn.enabled)

            toField.text = ""
            verify(sendBtn.enabled)
            mouseClick(sendBtn)
            compare(Messages.lastAsk("sendTo"), "+15550100")
        }

        function test_a_group_text_holds_up_to_twenty_people() {
            page.startNew()
            waitForRendering(page, 500)
            const numbers = []
            for (let i = 0; i < 25; i++)
                numbers.push("+1555010" + (i < 10 ? "0" + i : i))
            page.addRecipient(numbers.join(", "), "")
            compare(page.composeRecipients.length, page.groupLimit)
            compare(page.groupLimit, 20)
            verify(root.find(page, "toField").readOnly)
            page.removeRecipient(0)
            verify(!root.find(page, "toField").readOnly)
        }

        function test_a_clicked_text_link_starts_a_message_with_its_text() {
            const bodyField = root.find(page, "composeBodyInput")
            verify(bodyField)
            bodyField.text = ""

            // For another phone: left for its page.
            Messages.device = "other"
            Messages.composeTo = "+15550100"
            Messages.composeBody = "See you at 6"
            compare(bodyField.text, "")
            compare(Messages.composeBody, "See you at 6")

            // For this one: the people as chips, the text in the box, taken once.
            Messages.composeBody = ""
            Messages.composeTo = ""
            Messages.device = "phone"
            Messages.composeTo = "+15550100,+15550101"
            Messages.composeBody = "See you at 6"
            compare(page.composing, true)
            compare(page.composeRecipients.length, 2)
            compare(bodyField.text, "See you at 6")
            compare(Messages.composeBody, "")

            // What's typed stays.
            page.closeChat()
            Messages.composeTo = ""
            bodyField.text = "On my way"
            Messages.composeTo = "+15550100"
            Messages.composeBody = "See you at 6"
            compare(bodyField.text, "On my way")
            compare(Messages.composeBody, "")
            bodyField.text = ""
        }

        function test_replying_to_a_group_needs_group_texts_on_the_phone() {
            Messages.threads = JSON.stringify([{
                id: "g1", title: "Alice, Bob", addresses: "+15550100, +15550101", snippet: "hi",
                date: 1000000, unread: 0, group: true, photo: "", isChat: false, app: "",
                appName: "SMS", appIcon: "", canReply: true, lastSender: "", active: true
            }])
            Messages.thread = "g1"
            waitForRendering(page, 500)
            const bodyField = root.find(page, "composeBodyInput")
            verify(bodyField)
            verify(!bodyField.readOnly)

            Messages.canGroup = false
            verify(bodyField.readOnly)
            Messages.thread = ""
            Messages.threads = "[]"
        }
    }
}
