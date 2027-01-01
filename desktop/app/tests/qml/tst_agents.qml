// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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

    AgentsSection {
        id: section
        x: 1000
        width: 600
    }
    SignalSpy { id: folderAsked; target: section; signalName: "sendFolderRequested" }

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
            Agents.sendFolders = "[]"
            Agents.islandPrograms = "[]"
            Preferences.agentAccessEnabled = true
            Preferences.localApiEnabled = false
            Agents.clients = "[]"
            folderAsked.clear()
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

        function test_photos_are_shown_before_they_can_be_deleted() {
            const request = {
                id: "cf_1", client: "Helper", action: "photos.delete", title: "Delete photos", device: "Pixel 9",
                target: [{ label: "photos", value: "2" }, { label: "does", value: "trash" }], details: [],
                canRemember: false, photos: [], loading: true
            }
            Agents.confirmation = JSON.stringify(request)
            tryVerify(() => sheet.opened)
            const allow = findChild(root.Window.contentItem, "agentAllow")
            const photos = findChild(root.Window.contentItem, "agentPhotos")
            const unseen = findChild(root.Window.contentItem, "agentPhotosUnseen")
            tryVerify(() => sheet.armed, 3000)
            verify(!allow.enabled, "nothing to see yet")
            request.loading = false
            request.photos = ["", ""]
            Agents.confirmation = JSON.stringify(request)
            tryVerify(() => allow.enabled, 3000)
            verify(photos.visible)
            verify(unseen.visible && unseen.text.indexOf("2") >= 0)
        }

        function test_a_short_request_has_nothing_to_scroll() {
            ask([{ label: "to", value: "+15550100" }], [{ label: "message", value: "On my way" }])
            tryVerify(() => sheet.opened)
            const more = findChild(root.Window.contentItem, "agentMoreBelow")
            tryVerify(() => !more.visible)
        }

        function askToSend(canRemember) {
            Agents.confirmation = JSON.stringify({
                id: "cf_2", client: "Helper", action: "files.send", title: "Send files to a device", device: "Pixel 9",
                target: [{ label: "file", value: "report.pdf" }, { label: "folder", value: "C:\\Work" }],
                details: [], canRemember: canRemember, outside: true
            })
            tryVerify(() => sheet.opened)
        }
        function sheetButton(text) {
            return root.find(root.Window.contentItem, i => i.text === text && i.clicked !== undefined && i.visible)
        }

        function test_a_file_from_another_folder_names_it_and_can_be_sent_once() {
            askToSend(true)
            const target = findChild(root.Window.contentItem, "agentTarget")
            for (const words of ["File", "report.pdf", "Folder", "C:\\Work"])
                verify(root.find(target, i => i.text === words), words)
            verify(findChild(root.Window.contentItem, "agentOutside").visible)
            verify(!sheetButton("Allow once") && !sheetButton("Always allow for this agent"))
            verify(sheetButton("Always from this folder"))
            const once = sheetButton("Send once")
            tryVerify(() => once.enabled, 3000)
            once.clicked()
            compare(Agents.answers[Agents.answers.length - 1], ["cf_2", "allow"])
        }

        function test_files_from_several_folders_can_only_be_sent_once() {
            askToSend(false)
            verify(sheetButton("Send once"))
            verify(!sheetButton("Always from this folder"))
        }

        function test_a_tool_of_the_local_api_is_named_as_one() {
            Agents.confirmation = JSON.stringify({
                id: "cf_3", client: "Local automation API", action: "phone.type", title: "Type on the phone",
                device: "Pixel 9", target: [], details: [{ label: "text", value: "hi" }], canRemember: true, api: true
            })
            tryVerify(() => sheet.opened)
            const whose = findChild(root.Window.contentItem, "agentWhose")
            verify(whose.text.indexOf("local automation API") >= 0)
            verify(sheetButton("Always allow for tools") && !sheetButton("Always allow for this agent"))
        }

        function test_the_local_api_shows_with_agent_access_off() {
            const tool = { id: "local_api", label: "local api", name: "Local automation API", api: true, preset: "custom",
                           grants: [], devices: null, remembered: ["link.open"], paused: false, lastUsed: 5 }
            Agents.clients = JSON.stringify([tool])
            Preferences.agentAccessEnabled = false
            const card = findChild(section, "agentClients")
            verify(!card.visible, "off, it isn't there")
            Preferences.localApiEnabled = true
            tryVerify(() => card.visible)
            const button = text => root.find(card, i => i.text === text && i.clicked !== undefined && i.visible)
            tryVerify(() => button("Pause") !== null)
            verify(!button("Connect") && !button("Remove"), "it isn't connected or removed here")
            verify(findChild(section, "agentSendFolders").visible)
            button("Permissions").clicked()
            tryVerify(() => button("Ask again") !== null)
            verify(!root.find(card, i => i.text === "Only chosen devices" && i.visible))
        }

        function test_the_row_says_which_pause_it_is_and_resume_ends_either() {
            const show = (paused, asksPaused) => {
                Agents.clients = JSON.stringify([{ id: "local_api", label: "local api", name: "Local automation API",
                    api: true, preset: "custom", grants: [], devices: null, remembered: [], paused: paused,
                    asksPaused: asksPaused, lastUsed: 5 }])
            }
            const titled = text => root.find(findChild(section, "agentClients"), i => i.title === text) !== null
            const button = text => root.find(findChild(section, "agentClients"),
                                             i => i.text === text && i.clicked !== undefined && i.visible)
            Preferences.localApiEnabled = true
            for (const [paused, asks, title] of [
                    [false, true, "Local automation API · requests that ask you are paused"],
                    [true, false, "Local automation API · paused"]]) {
                show(paused, asks)
                tryVerify(() => titled(title), 3000, title)
                button("Resume").clicked()
                compare(Agents.calls[Agents.calls.length - 1], ["setPaused", "local_api", false])
            }
            show(false, false)
            tryVerify(() => titled("Local automation API"))
            verify(button("Pause") !== null)
        }

        function test_other_requests_say_nothing_about_folders() {
            ask([{ label: "to", value: "+15550100" }], [{ label: "message", value: "On my way" }])
            tryVerify(() => sheet.opened)
            verify(!findChild(root.Window.contentItem, "agentOutside").visible)
            verify(sheetButton("Allow once"))
        }

        function test_a_program_is_allowed_into_the_island_for_good_or_not() {
            Agents.confirmation = JSON.stringify({
                id: "cf_4", client: "Local automation API", action: "island.status",
                title: "Show a status in Nectar Island", device: null,
                target: [{ label: "app", value: "CC Switch" }], details: [], canRemember: false, api: true
            })
            tryVerify(() => sheet.opened)
            verify(root.find(findChild(root.Window.contentItem, "agentTarget"), i => i.text === "CC Switch"))
            verify(findChild(root.Window.contentItem, "agentIsland").visible)
            verify(sheetButton("Deny") && !sheetButton("Allow once") && !sheetButton("Always allow for tools"))
            const allow = sheetButton("Allow")
            tryVerify(() => allow.enabled, 3000)
            allow.clicked()
            compare(Agents.answers[Agents.answers.length - 1], ["cf_4", "allow"])
        }

        function test_each_program_in_the_island_has_its_switch() {
            const card = findChild(section, "islandPrograms")
            Preferences.localApiEnabled = true
            verify(!card.visible, "nobody asked yet")
            Agents.islandPrograms = JSON.stringify([{ name: "CC Switch", allowed: true }, { name: "Build", allowed: false }])
            tryVerify(() => card.visible)
            const toggle = name => root.find(card, i => i.label === name && i.flip !== undefined)
            tryVerify(() => toggle("Build") !== null)
            verify(toggle("CC Switch").checked && !toggle("Build").checked)
            toggle("CC Switch").flip()
            compare(Agents.calls[Agents.calls.length - 1], ["allowIslandProgram", "CC Switch", false])
            root.find(card, i => i.text === "Remove from list" && i.clicked !== undefined).clicked()
            compare(Agents.calls[Agents.calls.length - 1], ["removeIslandProgram", "CC Switch"])
            Preferences.localApiEnabled = false
            verify(!card.visible)
        }

        function test_the_folders_agents_send_from_can_be_added_and_removed() {
            const row = findChild(section, "agentSendFolders")
            verify(row.description.indexOf("None yet") === 0)
            root.find(row, i => i.text === "Add folder" && i.clicked !== undefined).clicked()
            compare(folderAsked.count, 1)
            Agents.sendFolders = JSON.stringify([{ path: "\\\\?\\C:\\Work", name: "C:\\Work" }])
            tryVerify(() => root.find(section, i => i.text === "C:\\Work") !== null)
            verify(row.description.indexOf("None yet") < 0)
            root.find(section, i => i.text === "Remove from list" && i.clicked !== undefined).clicked()
            compare(Agents.calls[Agents.calls.length - 1], ["removeSendFolder", "\\\\?\\C:\\Work"])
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
