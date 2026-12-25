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
            page.closeChat()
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
