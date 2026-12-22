// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// What the user sees before an agent acts, and how they limit an agent.
Item {
    id: root
    width: 700
    height: 900

    AgentConfirmSheet { id: sheet }
    AgentLimits {
        id: limits
        y: 500
        width: 400
        clientId: "c_1"
    }

    function find(item, test) {
        if (test(item))
            return item
        for (let i = 0; i < item.children.length; i++) {
            const found = find(item.children[i], test)
            if (found)
                return found
        }
        return null
    }

    function ask(target, details) {
        Agents.confirmation = JSON.stringify({
            id: "cf_1", client: "Helper", action: "sms.send", title: "Send a text message", device: "Pixel 9",
            target: target, details: details, canRemember: false
        })
    }

    TestCase {
        name: "Agents"
        when: windowShown

        function init() {
            Agents.confirmation = ""
            Agents.calls = []
            Agents.devices = JSON.stringify([{ id: "a", name: "Pixel 9" }, { id: "b", name: "Tablet" }])
            limits.allowed = null
            limits.remembered = []
        }
        function cleanup() { Agents.confirmation = "" }

        function test_the_recipient_stays_in_view_above_a_long_message() {
            ask([{ label: "to", value: "Anna (+15550100)" }],
                [{ label: "message", value: "\n".repeat(40) + "see you" }])
            tryVerify(() => sheet.opened)
            const target = findChild(root.Window.contentItem, "agentTarget")
            const details = findChild(root.Window.contentItem, "agentDetails")
            verify(target && details)
            verify(root.find(target, i => i.text === "Anna (+15550100)"), "named outside the box that scrolls")
            tryVerify(() => details.contentHeight > details.height)
            const more = findChild(root.Window.contentItem, "agentMoreBelow")
            verify(more.visible, "says there's more")
            details.contentY = details.contentHeight - details.height
            tryVerify(() => !more.visible)
            verify(target.mapToItem(null, 0, 0).y < details.mapToItem(null, 0, 0).y)
        }

        function test_a_short_request_has_nothing_to_scroll() {
            ask([{ label: "to", value: "+15550100" }], [{ label: "message", value: "On my way" }])
            tryVerify(() => sheet.opened)
            const more = findChild(root.Window.contentItem, "agentMoreBelow")
            tryVerify(() => !more.visible)
        }

        function test_an_agent_may_use_every_device_until_it_is_limited() {
            verify(!limits.limited)
            verify(!root.find(limits, i => i.text === "Tablet"))
            limits.allowed = ["a"]
            tryVerify(() => root.find(limits, i => i.text === "Tablet") !== null)
            const toggles = []
            root.find(limits, i => {
                if (i.toggled !== undefined && i.checked !== undefined && i.flip !== undefined) toggles.push(i)
                return false
            })
            compare(toggles.map(t => t.checked), [true, true, false])
            toggles[2].flip()
            compare(Agents.calls, [["allowDevice", "c_1", "b", true]])
        }

        function test_what_is_always_allowed_can_be_asked_about_again() {
            limits.remembered = ["files.send"]
            tryVerify(() => root.find(limits, i => i.text === "Send files to a device") !== null)
            root.find(limits, i => i.text === "Ask again" && i.clicked !== undefined).clicked()
            compare(Agents.calls, [["askAgain", "c_1", "files.send"]])
        }
    }
}
