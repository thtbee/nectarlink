// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Draws what other programs show in Nectar Island, the question about one and their list in
// Settings, for a person to look at, as tst_pictures.qml draws Home: each look is a PNG in the
// folder this runs in.
Item {
    id: root
    width: 200
    height: 200

    FontLoader { source: "../../../../../assets/fonts/Figtree.ttf" }
    FontLoader { source: "../../../../../assets/fonts/SpaceMono-Regular.ttf" }
    FontLoader { source: "../../../../../assets/fonts/InstrumentSerif-Regular.ttf" }

    Component { id: islandComponent; IslandWindow {} }
    // Stands for the desktop under the Island.
    Component {
        id: behindComponent
        Rectangle {
            z: -1
            color: Theme.dark ? "#39424e" : "#c9d6e2"
        }
    }
    Component {
        id: settingsComponent
        Window {
            visible: true
            width: 640
            height: 190
            color: Theme.surface
            AgentsSection { x: 16; y: 16; width: parent.width - 32 }
        }
    }
    Component {
        id: askComponent
        Window {
            visible: true
            width: 640
            height: 460
            color: Theme.surface
            AgentConfirmSheet { anchors.fill: parent }
        }
    }

    TestCase {
        name: "IslandPictures"
        when: windowShown

        readonly property var quota: ({
            program: "CC Switch", start: 2, icon: "sparkle", text: "62% of the session left", value: 62,
            endsAt: null, resetsAt: null, lines: []
        })

        function cleanup() {
            Agents.islandStatuses = "[]"
            Agents.islandPrograms = "[]"
            Agents.confirmation = ""
            Preferences.localApiEnabled = false
            Preferences.agentAccessEnabled = true
            Preferences.nectarIsland = false
            Preferences.nectarIslandLook = "dark"
            Preferences.nectarIslandSmall = false
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
        }

        function write(item, name) {
            let saved = false
            item.grabToImage(result => { saved = result.saveToFile("island-" + name + ".png") }, Qt.size(item.width * 2, item.height * 2))
            tryVerify(() => saved, 5000, "the picture is written")
        }

        function test_what_a_program_shows_data() {
            const inTwoHours = Math.floor(Date.now() / 1000) + 2 * 3600
            return [
                { tag: "closed", status: {} },
                { tag: "closed-long", status: { program: "A name of 24 characters",
                                                text: "a text that is much longer than the pill has room for" } },
                { tag: "closed-novalue", status: { program: "Build", icon: "terminal", text: "Tests are running", value: null } },
                { tag: "small", small: true, status: {} },
                { tag: "open", open: true, status: { resetsAt: inTwoHours } },
                { tag: "open-lines", open: true, two: true, status: { resetsAt: inTwoHours,
                    lines: [{ label: "Session", value: "62% left" }, { label: "Week", value: "80% left" }] } },
                { tag: "open-rtl", open: true, rtl: true, status: { program: "مساعد", text: "بقي 62%",
                    lines: [{ label: "الجلسة", value: "62%" }, { label: "الأسبوع", value: "80%" }] } }
            ]
        }
        function test_what_a_program_shows(data) {
            for (const mode of ["dark", "light"]) {
                Preferences.colorMode = mode
                Preferences.nectarIsland = true
                Preferences.nectarIslandLook = "theme"
                Preferences.nectarIslandSmall = Boolean(data.small)
                const first = Object.assign({}, quota, data.status)
                Agents.islandStatuses = JSON.stringify(data.two ? [first, Object.assign({}, quota, { program: "Build", start: 1 })] : [first])
                const island = createTemporaryObject(islandComponent, root)
                if (data.rtl)
                    island.LayoutMirroring.enabled = true
                createTemporaryObject(behindComponent, island.contentItem, { width: island.width, height: island.height })
                tryCompare(island, "mode", "status")
                island.peeking = false
                if (data.open) {
                    island.menuHeldExpanded = true
                    island.contextMenuWindow.opened = true
                    tryVerify(() => island.expanded)
                }
                wait(500)
                write(island.contentItem, data.tag + "-" + mode)
                island.contextMenuWindow.opened = false
                island.destroy()
                wait(0)
            }
        }

        function test_the_question_and_the_list_data() {
            return [{ tag: "light", mode: "light" }, { tag: "dark", mode: "dark" },
                    { tag: "narrow", mode: "light", width: 380 }]
        }
        function test_the_question_and_the_list(data) {
            Preferences.colorMode = data.mode
            Preferences.agentAccessEnabled = false
            Preferences.localApiEnabled = true
            Preferences.nectarIsland = true
            const size = data.width ? { width: data.width, height: 700 } : { height: 560 }
            Agents.islandPrograms = JSON.stringify([{ name: "CC Switch", allowed: true }, { name: "Build", allowed: false }])
            const list = createTemporaryObject(settingsComponent, root, size)
            wait(500)
            write(list.contentItem, "settings-" + data.tag)
            Agents.confirmation = JSON.stringify({
                id: "cf_1", client: "Local automation API", action: "island.status",
                title: "Show a status in Nectar Island", device: null,
                target: [{ label: "app", value: "CC Switch" }], details: [], canRemember: false, api: true
            })
            const ask = createTemporaryObject(askComponent, root, size)
            wait(1500)
            write(ask.contentItem, "ask-" + data.tag)
        }
    }
}
