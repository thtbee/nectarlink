// SPDX-License-Identifier: GPL-3.0-or-later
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
            waitForRendering(page)

            const toField = root.find(page, "toField")
            const addBtn = root.find(page, "addRecipientButton")
            const bodyField = root.find(page, "composeBodyInput")
            const sendBtn = root.find(page, "composeSendButton")
            verify(toField && addBtn && bodyField && sendBtn)

            // Search for Alice and pick her via the + button (resolves contact match).
            toField.text = "Ali"
            compare(page.recipientMatches.length, 1)
            waitForRendering(addBtn)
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
            waitForRendering(page)
            const rmBtn = root.find(page, "removeRecipientBtn_0")
            tryVerify(() => rmBtn !== null && rmBtn.visible && rmBtn.width > 0)
            waitForRendering(rmBtn)
            mouseClick(rmBtn)
            compare(page.composeRecipients.length, 1)
            compare(page.composeRecipients[0].number, "+15550101")

            toField.text = "+15550102"
            waitForRendering(addBtn)
            mouseClick(addBtn)
            compare(page.composeRecipients.length, 2)

            // Send with both recipients as chips and verify Messages.sendTo payload.
            bodyField.text = "Meet at 5"
            waitForRendering(sendBtn)
            mouseClick(sendBtn)
            compare(Messages.lastAsk("sendTo"), "+15550101, +15550102")
            compare(page.composeRecipients.length, 0)
            compare(page.composing, false)
        }

        function test_backspace_removes_last_chip_and_pending_input_joins_on_send() {
            page.startNew()
            waitForRendering(page)
            const toField = root.find(page, "toField")
            const bodyField = root.find(page, "composeBodyInput")
            const sendBtn = root.find(page, "composeSendButton")
            verify(toField && bodyField && sendBtn)

            page.addRecipient("+15550100", "Alice")
            page.addRecipient("+15550101", "")
            compare(page.composeRecipients.length, 2)

            toField.forceActiveFocus()
            tryVerify(() => toField.activeFocus)
            waitForRendering(toField)
            keyClick(Qt.Key_Backspace)
            compare(page.composeRecipients.length, 1)
            compare(page.composeRecipients[0].number, "+15550100")

            // Leave a second number typed (not yet committed as a chip) and hit Send.
            toField.text = "+15550109"
            bodyField.text = "Hey all"
            waitForRendering(sendBtn)
            mouseClick(sendBtn)
            compare(Messages.lastAsk("sendTo"), "+15550100, +15550109")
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
    }
}
