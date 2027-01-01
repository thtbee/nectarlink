// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Settings as it is before its sections move to their own files: it loads
// with the stubs, every section is built with its title, the sidebar and
// One page show those titles, search finds a row in every section, and
// links reach their rows through findRow and openTarget. Opening it builds
// only the section on screen and builds the rest after its first frame;
// search and links build what they need at once, and sheets are built the
// first time they open.
Item {
    id: root
    width: 1100
    height: 800

    Component {
        id: pageComponent
        SettingsPage {
            width: root.width
            height: root.height
            active: true
        }
    }

    TestCase {
        name: "SettingsPage"
        when: windowShown

        // The sections in the order links, the sidebar and One page use.
        readonly property var sectionIds: [
            "devices", "permissions", "install_phone",
            "calls", "messages", "notifications", "photos", "files", "clipboard", "screen",
            "camera", "sound", "control", "lock_wake",
            "appearance", "general", "shortcuts", "agents", "storage", "connection", "updates", "help"
        ]

        // `changes`: what differs from a connected Pixel 9.
        function addPhone(changes) {
            DeviceList.append(Object.assign({
                deviceId: "phone-1", name: "Pixel 9", rawName: "Pixel 9", hasNickname: false,
                kind: "phone", os: "android", osVersion: "15", model: "Pixel 9", online: true,
                path: "lan", rttMs: 12, battery: 80, charging: false, batteryPlugged: "",
                batteryFullIn: -1, cellBars: -1, cellType: "", wifiBars: 3, power: "assist",
                lastSeen: 0, pairedAt: 0, accent: "", screen: "", reconnect: true,
                proximity: "", proximityReason: "", removedByPeer: false, notifyHeldAway: false, awayNotify: true,
                awayControl: true, proximityLevel: "room", proximityRssi: -999
            }, changes || {}))
            DeviceList.revision += 1
        }

        function make() {
            const page = createTemporaryObject(pageComponent, root)
            verify(page, "SettingsPage loads with the stubs")
            return page
        }

        function rowsOf(page, id) {
            const rows = []
            page.collectRows(page.sectionItem(id), id, rows)
            return rows
        }

        // Every section built: the ones off screen build after the first frame.
        function waitForSections(page) {
            tryVerify(() => page.categories.every((c) => page.sectionItem(c.id).loaded),
                      5000, "every section builds in the background")
        }

        // The sheets and file dialogs, built when first used (OnDemand).
        function onDemandParts(page) {
            const parts = []
            for (let i = 0; i < page.children.length; i++) {
                const child = page.children[i]
                if (child.part !== undefined && typeof child.load === "function")
                    parts.push(child)
            }
            return parts
        }

        function shownTexts(item, into) {
            if (!item || !item.visible)
                return into
            if (typeof item.text === "string" && item.text.length > 0)
                into.push(item.text)
            const kids = item.children
            for (let i = 0; i < kids.length; i++)
                shownTexts(kids[i], into)
            return into
        }

        function init() {
            DeviceList.clear()
            DeviceList.revision += 1
            Preferences.settingsLayout = "sidebar"
            Preferences.newSettings = "[]"
            Preferences.clipboardExcludedAppsSupported = true
            Preferences.clipboardExcludedApps = "[]"
            AppController.featureStates = ({})
            AppController.pointerPeers = ({})
            AppController.capsRevision += 1
        }

        function cleanup() {
            AppController.foundSettings = null
            AppController.secureDesktopOrphansForTest = 0
            Updater.onlyMe = false
            Updater.goBackTo = ""
            DeviceList.clear()
            DeviceList.revision += 1
            Preferences.settingsLayout = "sidebar"
            Preferences.chatRetentionDays = 0
            Preferences.chatNotesToDelete = 0
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Preferences.recordingsFolder = ""
            Preferences.textSize = 100
            Preferences.disconnectAlerts = false
            Preferences.resetRailPages()
            Preferences.shelfControls = '{"closeOnCopy":false,"autoCloseSeconds":0,"showClipDevice":true,"edgeEnabled":false,"edgeLeft":false,"edgeOffset":50,"edgeHeight":25,"edgeThickness":4,"edgeIndicator":"off"}'
            Preferences.besidePlaces = "[]"
            Preferences.besideOptions = "{}"
            Preferences.besidePreviewCalls = 0
            AppController.sendsMouseForTest = Qt.platform.os === "windows"
            AppController.pointerPeers = ({})
            NotificationList.apps = "[]"
            NotificationList.reset()
        }

        function segmentedsIn(item, into) {
            if (!item)
                return into
            if (item.unwrappedWidth !== undefined && item.builtCount !== undefined)
                into.push(item)
            for (let i = 0; i < item.children.length; i++)
                segmentedsIn(item.children[i], into)
            return into
        }

        // A choice's option items, in its Flow.
        function optionsOf(s) {
            const opts = []
            for (let i = 0; i < s.children.length; i++) {
                const flow = s.children[i]
                if (flow.flow === undefined)
                    continue
                for (let j = 0; j < flow.children.length; j++) {
                    if (flow.children[j].naturalWidth !== undefined)
                        opts.push(flow.children[j])
                }
            }
            return opts
        }

        // The ListRow or app row a choice sits in, if it's in one.
        function rowOfChoice(s) {
            for (let p = s.parent; p; p = p.parent) {
                if (p.fullRoom !== undefined || (p.app !== undefined && p.rule !== undefined))
                    return p
            }
            return null
        }

        function test_loads_without_script_errors() {
            failOnWarning(/ReferenceError/)
            failOnWarning(/TypeError/)
            failOnWarning(/Required property/)
            failOnWarning(/Unable to assign \[undefined\]/)
            addPhone()
            const page = make()
            waitForSections(page)
            compare(page.currentSection, "devices")
        }

        function test_every_section_is_built_with_its_title() {
            const page = make()
            compare(page.categories.map((c) => c.id), sectionIds)
            compare(page.groups.map((g) => g.id), ["devices", "features", "app"])
            for (let i = 0; i < page.categories.length; i++) {
                const c = page.categories[i]
                const section = page.sectionItem(c.id)
                verify(section !== null, c.id + " has a section")
                compare(section.title, c.title, c.id)
                compare(section.subtitle, c.subtitle, c.id)
                compare(page.sectionTitle(c.id), c.title, c.id)
            }
            compare(page.groupLabelFor("devices"), page.groupTitle("devices"))
            compare(page.groupLabelFor("calls"), page.groupTitle("features"))
            compare(page.groupLabelFor("appearance"), page.groupTitle("app"))
            compare(page.groupLabelFor("permissions"), "")
        }

        function test_the_sidebar_shows_every_section_and_group_title() {
            const page = make()
            verify(!page.onePage)
            const texts = shownTexts(page, [])
            for (let i = 0; i < page.groups.length; i++)
                verify(texts.indexOf(page.groups[i].title) >= 0, page.groups[i].title)
            for (let i = 0; i < page.categories.length; i++)
                verify(texts.indexOf(page.categories[i].title) >= 0, page.categories[i].title)
        }

        function test_the_sidebar_shows_one_section_at_a_time() {
            const page = make()
            verify(page.sectionItem("devices").visible)
            page.showSection("camera")
            compare(page.currentSection, "camera")
            tryVerify(() => page.sectionItem("camera").visible)
            tryVerify(() => !page.sectionItem("devices").visible)
            page.showSection("no_such_section")
            compare(page.currentSection, "camera", "an unknown section changes nothing")
        }

        function test_one_page_shows_every_section_header() {
            Preferences.settingsLayout = "one_page"
            const page = make()
            verify(page.onePage)
            for (let i = 0; i < page.categories.length; i++) {
                const c = page.categories[i]
                const section = page.sectionItem(c.id)
                verify(section.visible, c.id + " shows on one page")
                verify(section.header.visible, c.id + " has its header")
                compare(section.header.title, c.title, c.id)
            }
        }

        function test_search_skips_rows_for_other_platforms() {
            const page = make()
            for (const [title, os] of [["Quiet hours", "windows"], ["Network interface", "linux"],
                                       ["Island style", "osx"], ["Microphone for other apps", "windows"]]) {
                compare(page.findSettings(title).some(r => r.title === title), Qt.platform.os === os, title)
            }
        }

        // Words that no row's text has any more, but people look for.
        function test_search_finds_rows_by_words_they_do_not_show() {
            if (Qt.platform.os === "osx") skip("these rows aren't on a Mac")
            Preferences.nectarIslandMedia = true
            const page = make()
            waitForSections(page)
            const looked = [["music videos", "This PC's players too"], ["music videos", "Media during notification sounds"],
                            ["taskbar", "Active player at bottom"]]
            if (Qt.platform.os === "windows")
                looked.push(["pointer", "Tray hover"], ["scrolling", "Tray mouse wheel"],
                            ["virtual monitor", "Turn off the extra monitor when it isn't used"])
            for (const [words, title] of looked)
                verify(page.findSettings(words).some((r) => r.title === title), words + " finds " + title)
        }

        function test_search_finds_a_row_in_every_section() {
            addPhone()
            const page = make()
            waitForSections(page)
            // Device cards (Permissions, each feature's switches) follow the device list.
            tryVerify(() => rowsOf(page, "permissions").length > 0)
            for (let i = 0; i < sectionIds.length; i++) {
                const id = sectionIds[i]
                const rows = rowsOf(page, id)
                if (id === "install_phone") {
                    // Its steps aren't rows; the section itself is found by name.
                    compare(rows.length, 0)
                    verify(page.findSettings(page.sectionTitle(id)).some((r) => r.section === id),
                           "the Install on a phone section is found by its name")
                    continue
                }
                verify(rows.length > 0, id + " has searchable rows")
                let found = false
                for (let r = 0; r < rows.length && !found; r++)
                    found = page.findSettings(rows[r].title).some((hit) => hit.section === id && hit.item === rows[r].item)
                verify(found, "search finds a row in " + id)
            }
        }

        // Arabic and Persian only: the app's direction, under the language (#1696).
        function test_direction_is_offered_in_arabic_and_persian() {
            const page = make()
            page.currentSection = "general"
            let row = null
            for (const language of ["ar", "fa"]) {
                Preferences.uiLanguage = language
                row = page.findRow("general", "directionRow")
                verify(row !== null, language)
                tryVerify(() => row.visible, 5000, language)
            }
            for (const language of ["en", "de", "ja"]) {
                Preferences.uiLanguage = language
                verify(!row.visible, language)
                compare(page.findRow("general", "directionRow"), null, "search leaves it out too")
            }
            Preferences.uiLanguage = "fa"
            const choice = findChild(row, "directionChoice")
            compare(choice.value, "", "the language's own until picked")
            compare(choice.options.map((o) => o.value), ["", "ltr"])
            choice.picked("ltr")
            compare(Preferences.layoutDirection, "ltr")
            compare(choice.value, "ltr")
            Preferences.layoutDirection = ""
            Preferences.uiLanguage = "en"
        }

        function test_typing_a_search_lists_results() {
            const page = make()
            page.searchQuery = "nectar island"
            verify(page.searchResults.some((r) => r.section === "general" && r.title === "Nectar Island"))
            page.searchQuery = "quit"
            verify(page.searchResults.some((r) => r.section === "general" && r.title === "Quit NectarLink"))
            // Install on a phone has no rows, so its name finds the section itself.
            page.searchQuery = page.sectionTitle("install_phone")
            verify(page.searchResults.some((r) => r.section === "install_phone" && r.item === null),
                   "a section is found by its name")
            page.searchQuery = ""
            compare(page.searchResults.length, 0)
        }

        // The app ranks: the page shows what it's told, in that order.
        function test_results_keep_the_order_they_are_found_in() {
            const page = make()
            const all = page.readSearchRows()
            const place = (title) => all.rows.findIndex((r) => r.title === title)
            const wanted = [place("Theme"), place("Nectar Island"), place("Mode")]
            verify(wanted.every((i) => i >= 0))
            AppController.foundSettings = wanted
            page.searchQuery = "anything"
            compare(page.searchResults.map((r) => r.title), ["Theme", "Nectar Island", "Mode"])
            AppController.foundSettings = null
            page.searchQuery = ""
            compare(page.searchRows, null, "the rows are let go")
        }

        function test_what_a_row_offers_is_searched_too() {
            const page = make()
            const rows = JSON.parse(page.readSearchRows().json)
            const mode = rows.find((r) => r.section === "appearance" && r.title === "Mode")
            compare(mode.choices, "System, Light, Dark")
            // A row takes only its own.
            compare(rows.find((r) => r.section === "appearance" && r.title === "Color").choices, "")
            const sections = rows.filter((r) => r.isSection).map((r) => r.section)
            compare(sections, sectionIds)
        }

        // Every row there is, in every section: the search has those the section shows when it's
        // open, and no other. A new row needs nothing for it.
        function test_search_has_the_rows_that_are_there_and_no_others_data() {
            return [
                { tag: "nothing paired", os: [], more: false, layout: "sidebar" },
                { tag: "an Android phone", os: ["android"], more: false, layout: "sidebar" },
                { tag: "one page, folded", os: ["android"], more: false, layout: "one_page" },
                { tag: "an iPhone too, and what shows only sometimes", os: ["android", "ios"], more: true, layout: "sidebar" }
            ]
        }
        function test_search_has_the_rows_that_are_there_and_no_others(data) {
            data.os.forEach((os, i) => addPhone({ deviceId: "phone-" + (i + 1), name: os, rawName: os, os: os }))
            Preferences.settingsLayout = data.layout
            AppController.secureDesktopOrphansForTest = data.more ? 1 : 0
            Updater.onlyMe = data.more
            Updater.goBackTo = data.more ? "0.1.8" : ""
            const page = make()
            waitForSections(page)
            compare(page.onePage, data.layout !== "sidebar")
            const found = page.readSearchRows().rows.filter((r) => r.item !== null)
            verify(found.length > 80, "it looked through the sections")
            for (const id of sectionIds) {
                verify(!page.sectionItem(id).reading)
                page.showSection(id)
                tryVerify(() => !page.sectionItem(id).header.visible || page.sectionItem(id).shown)
                for (const row of rowsOf(page, id))
                    compare(found.some((r) => r.item === row.item), row.item.visible, id + ": " + row.title)
            }
            // What would be untrue where it isn't so.
            const has = (title) => found.some((r) => r.title === title)
            compare(has("Unpaired phones can still answer administrator prompts"), data.more && Qt.platform.os === "windows")
            compare(has("Installed only for you"), data.more)
            compare(found.some((r) => r.title.startsWith("Go back to")), data.more)
            compare(has("Wake NectarLink on this iPhone (Preview)"), data.os.indexOf("ios") >= 0)
            compare(has("Show the phones' folders in"), Qt.platform.os === "linux")
            compare(has("Phone files opened on this PC"), Qt.platform.os === "windows")
        }

        function test_a_search_is_read_again_when_the_page_is_back() {
            const page = make()
            page.searchQuery = "nectar island"
            const has = () => page.searchResults.some((r) => r.title === "Nectar Island")
            verify(has())
            page.active = false
            addPhone()
            wait(50)
            page.active = true
            tryVerify(() => page.searchRows !== null && has())
        }

        function test_more_than_a_dozen_results_are_a_click_away() {
            const page = make()
            page.searchQuery = "e"
            verify(page.searchResults.length > page.firstResults)
            compare(page.shownResults.length, page.firstResults)
            const more = findChild(page, "moreSettingsFound")
            verify(more.visible)
            more.clicked()
            compare(page.shownResults.length, page.searchResults.length)
            verify(!more.visible)
            page.searchQuery = "a"
            compare(page.shownResults.length, page.firstResults, "a new search starts short")
        }

        // The Command palette links to a row by its title, or by its object
        // name when another row has the same one.
        function test_a_link_opens_a_row_by_its_title() {
            const page = make()
            waitForSections(page)
            const links = [["settings:appearance:Mode", "appearance", "Mode"],
                           ["settings:storage:Clipboard history", "storage", "Clipboard history"]]
            if (Qt.platform.os !== "osx")
                links.push(["settings:screen:pc-screen-frame-rate", "screen", "Frame rate"])
            for (const [link, section, title] of links) {
                const row = page.findRow(section, link.split(":").slice(2).join(":"))
                verify(row !== null, link)
                compare(row.title, title)
                page.openTarget(link)
                compare(page.currentSection, section)
                tryVerify(() => flashOnRow(page, row), 3000, link + ": its row is shown")
                verify(rowInView(page, row), link + ": in view")
            }
        }

        function test_a_link_to_a_row_that_is_hidden_opens_its_section() {
            Preferences.theme = "graphite"
            const page = make()
            page.openTarget("settings:appearance:Color")
            compare(page.currentSection, "appearance")
            wait(300)
            compare(page.flashRow, null)
        }

        function test_a_hidden_row_shows_where_it_is_data() {
            return [
                { tag: "sidebar", layout: "sidebar", width: 1100 },
                { tag: "one page", layout: "one_page", width: 1100 },
                { tag: "narrow", layout: "sidebar", width: 600 }
            ]
        }

        // A setting that's on the page twice, with the first one hidden, is found where it
        // shows. One that shows nowhere is at its section, which on one page is far down.
        function test_a_hidden_row_shows_where_it_is(data) {
            Preferences.settingsLayout = data.layout
            Preferences.theme = "graphite"
            AppController.sendsMouseForTest = true
            addPhone()
            addPhone({ deviceId: "phone-2", name: "Pixel 8", rawName: "Pixel 8" })
            Preferences.besidePlaces = JSON.stringify([{ device: "phone-2", side: "right", monitor: "" }])
            const page = make()
            page.width = data.width
            waitForSections(page)
            compare(page.onePage, data.tag !== "sidebar")

            const found = [["control", "Edge delay"]]
            for (const [section, title] of found) {
                const open = [
                    () => page.openTarget("settings:" + section + ":" + title),
                    () => {
                        page.searchQuery = title
                        page.openResult(page.searchResults.find((r) => r.section === section && r.title === title))
                    }
                ]
                for (const way of open) {
                    page.flashRow = null
                    way()
                    tryVerify(() => page.flashRow !== null && flashOnRow(page, page.flashRow), 3000, title + " is lit up")
                    compare(page.flashRow.title, title)
                    verify(page.flashRow !== page.findRow(section, title), "the first one is hidden")
                    verify(rowInView(page, page.flashRow), title + " is in view")
                }
            }

            page.flashRow = null
            page.openTarget("settings:appearance:Color")
            if (page.onePage) {
                const header = page.sectionItem("appearance").header
                tryVerify(() => flashOnRow(page, header), 3000, "its section is lit up")
                verify(rowInView(page, header))
            } else {
                wait(300)
                compare(page.flashRow, null)
            }
        }

        function test_findRow_finds_rows_by_key_object_name_and_title() {
            addPhone()
            const page = make()
            const cases = [
                // By the title links name.
                ["general", "island", "Nectar Island"],
                ["sound", "speaker", "Stream PC audio to phone"],
                ["camera", "webcam", "Virtual camera add-on"],
                ["files", "folder_sync", "Synced folders"],
                ["files", "recordings", "Voice recordings"],
                ["lock_wake", "wol", "Wake from your phone"],
                ["help", "report", "Report a problem"],
                ["shortcuts", "palette", "Command palette"],
                ["shortcuts", "shelf", "Shelf"],
                ["clipboard", "passwords", "Sync copied passwords"],
                ["clipboard", "sync-clipboard", "Sync clipboard"],
                ["notifications", "battery", "Battery alerts"],
                ["photos", "photo-backup", "Photo backup"],
                ["calls", "calls", "Microphone for calls"],
                ["calls", "callSpeakerRow", "Speaker for calls"],
                // By its New key.
                ["devices", "own-name", "This PC's name"],
                ["files", "received-folder", "Save received files in"],
                ["screen", "frame-rate", "Frame rate"],
                // By its object name.
                ["files", "receivedFolderRow", "Save received files in"],
                ["general", "on-close", "When closing the window"],
                ["clipboard", "clipboard-excluded-apps", "Apps kept out of clipboard history"]
            ]
            for (let i = 0; i < cases.length; i++) {
                const row = page.findRow(cases[i][0], cases[i][1])
                if ((Qt.platform.os === "osx" && (cases[i][0] === "shortcuts" || cases[i][1] === "passwords"
                                                   || cases[i][1] === "wol"))
                        || (Qt.platform.os === "linux" && (cases[i][1] === "calls" || cases[i][1] === "callSpeakerRow"))) {
                    compare(row, null)
                    continue
                }
                verify(row !== null, cases[i][0] + ":" + cases[i][1])
                compare(row.title, cases[i][2], cases[i][0] + ":" + cases[i][1])
            }
            compare(page.findRow("general", "no-such-row"), null)
            compare(page.findRow("help", "island"), null, "a row is looked for in its own section")
        }

        function test_remote_grants_follow_local_platform() {
            const page = make()
            const rows = JSON.parse(page.chipRows)
            const supported = ["windows", "linux"].includes(Qt.platform.os)
            compare(rows.screen.some(r => r.toggle === "pc_mirror"), supported)
            verify(rows.control.some(r => r.toggle === "remote_input"))
            compare(rows.control.some(r => r.toggle === "commands"), supported)
            verify(rows.control.some(r => r.toggle === "toggles"))
            verify(rows.files.some(r => r.toggle === "pc_folders"))
        }

        function test_another_pc_has_a_screen_switch_of_its_own() {
            if (!["windows", "linux"].includes(Qt.platform.os))
                skip("this PC's screen isn't shared from here")
            // Allowed as if it were a phone, by an older version: that doesn't count, and doesn't show.
            AppController.deviceTogglesFor = { "pc-1": [{ name: "pc_mirror", on: true }, { name: "pc_screen", on: false }] }
            addPhone({ deviceId: "pc-1", name: "Studio PC", rawName: "Studio PC", kind: "desktop", os: "windows" })
            const page = make()
            page.showSection("screen")
            const section = page.sectionItem("screen")
            tryVerify(() => findChild(section, "row:pc_screen"))
            compare(findChild(section, "row:pc_mirror"), null)
            const toggle = findChild(section, "toggle:pc_screen")
            verify(!toggle.checked && toggle.enabled)
            toggle.toggled(true)
            tryVerify(() => AppController.deviceToggles("pc-1").find(t => t.name === "pc_screen").on)
            AppController.deviceTogglesFor = ({})
        }

        // Unpairing can't take the right to answer administrator prompts away without Windows.
        function test_phones_that_still_answer_prompts_can_be_removed() {
            if (Qt.platform.os !== "windows")
                skip("Administrator prompts are Windows'")
            const page = make()
            page.showSection("control")
            const section = page.sectionItem("control")
            tryVerify(() => findChild(section, "promptsLeftCard") !== null)
            const card = findChild(section, "promptsLeftCard")
            verify(!card.visible)
            AppController.secureDesktopOrphansForTest = 1
            // As when a phone unpairs itself: only the devices change.
            DeviceList.revision += 1
            verify(card.visible)
            const calls = AppController.removeSecureDesktopOrphansCalls
            findChild(card, "promptsLeftRemove").clicked()
            compare(AppController.removeSecureDesktopOrphansCalls, calls + 1)
            AppController.secureDesktopResult("orphans", "declined")
            verify(card.failed)
            AppController.secureDesktopOrphansForTest = 0
            AppController.secureDesktopResult("orphans", "ok")
            AppController.togglesRevision += 1
            verify(!card.failed)
            verify(!card.visible)
        }

        function test_every_choice_lays_out_in_a_line_when_it_fits_data() {
            return [{ tag: "100%", textSize: 100 }, { tag: "200%", textSize: 200 }]
        }

        // Nightly 5: sections built in the background stacked their choices
        // one per line, in tall rows that ran over the rows below.
        function test_every_choice_lays_out_in_a_line_when_it_fits(data) {
            NotificationList.apps = JSON.stringify([
                { app: "org.mozilla.fenix", name: "Firefox Nightly", icon: "", rule: "show" },
                { app: "com.whatsapp", name: "WhatsApp", icon: "", rule: "quiet" }
            ])
            Preferences.textSize = data.textSize
            addPhone()
            const page = make()
            waitForSections(page)
            const looks = ["hive", "bloom", "glass", "graphite", "fluent"]
            let checked = 0
            for (let k = 0; k < looks.length; k++) {
                Preferences.theme = looks[k]
                for (let i = 0; i < sectionIds.length; i++) {
                    const id = sectionIds[i]
                    page.showSection(id)
                    waitForPolish(root.Window.window)
                    const all = segmentedsIn(page.sectionItem(id), [])
                    for (let j = 0; j < all.length; j++) {
                        const s = all[j]
                        if (!s.visible)
                            continue
                        const what = looks[k] + " " + data.tag + " " + id + " " + JSON.stringify(s.options.map((o) => o.label))
                        compare(s.builtCount, s.options.length, what + ": every option built")
                        const opts = optionsOf(s)
                        compare(opts.length, s.options.length, what + ": every option placed")
                        let natural = 6 + 2 * Math.max(0, opts.length - 1)
                        for (let o = 0; o < opts.length; o++)
                            natural += opts[o].naturalWidth
                        fuzzyCompare(s.unwrappedWidth, natural, 0.5, what + ": measured with every option there")
                        if (s.selectedIndex >= 0) {
                            verify(s.selectedItem !== null, what + ": the saved value's option is known")
                            verify(findChild(s, "segmentedHighlight").visible, what + ": the pill shows under it")
                        }
                        if (s.widthLimit <= 0 || s.unwrappedWidth <= s.widthLimit)
                            compare(s.height, s.singleHeight, what + ": one line when it fits")
                        else
                            verify(s.width <= s.widthLimit + 0.5, what + ": wraps inside its room")
                        const row = rowOfChoice(s)
                        if (row) {
                            const p = s.mapToItem(row, 0, 0)
                            verify(p.x >= -0.5 && p.x + s.width <= row.width + 0.5,
                                   what + ": inside its row's width (" + p.x + " + " + s.width + " in " + row.width + ")")
                            verify(p.y >= -0.5 && p.y + s.height <= row.height + 0.5,
                                   what + ": inside its row's height (" + p.y + " + " + s.height + " in " + row.height + ")")
                        }
                        checked++
                    }
                }
            }
            verify(checked > 6 * looks.length, "the choices across Settings were checked (" + checked + ")")
        }

        // The shown choice in a section that offers all these values.
        function choiceWith(page, id, values) {
            const all = segmentedsIn(page.sectionItem(id), [])
            for (let i = 0; i < all.length; i++) {
                const offered = all[i].options.map((o) => String(o.value))
                if (all[i].visible && values.every((v) => offered.indexOf(v) >= 0))
                    return all[i]
            }
            return null
        }

        // Scrolls Settings so the item is in the window, for a real click.
        function bringIntoView(item) {
            for (let p = item.parent; p; p = p.parent) {
                if (p.contentY !== undefined && p.flickableDirection !== undefined) {
                    const y = item.mapToItem(p.contentItem, 0, 0).y
                    p.contentY = Math.max(0, Math.min(y - 120, p.contentHeight - p.height))
                    break
                }
            }
            waitForPolish(root.Window.window)
            const at = item.mapToItem(root, 0, 0)
            verify(at.y >= 0 && at.y + item.height <= root.height, "the option is in the window to click")
        }

        function clickOption(s, value) {
            const opt = optionFor(s, value)
            verify(opt !== null, value + " is offered")
            bringIntoView(opt)
            mouseClick(opt)
        }

        function optionFor(s, value) {
            const opts = optionsOf(s)
            for (let i = 0; i < opts.length; i++) {
                if (String(opts[i].modelData.value) === value)
                    return opts[i]
            }
            return null
        }

        function test_pc_screen_quality_and_follow_phone() {
            if (Qt.platform.os === "osx")
                skip("PC screen sharing isn't available on macOS")
            const oldResolution = Preferences.pcScreenResolution
            const oldFps = Preferences.pcScreenFps
            try {
                addPhone()
                const page = make()
                waitForSections(page)
                page.showSection("screen")
                tryVerify(() => page.sectionItem("screen").visible)
                waitForPolish(root.Window.window)
                const resolution = choiceWith(page, "screen", ["0", "480", "720", "1080", "1440"])
                const rate = choiceWith(page, "screen", ["0", "15", "30", "60", "90"])
                verify(resolution !== null && rate !== null)
                verify(optionFor(rate, "120") === null)
                clickOption(resolution, "1440")
                clickOption(rate, "90")
                compare(Preferences.pcScreenResolution, 1440)
                compare(Preferences.pcScreenFps, 90)
                clickOption(resolution, "0")
                compare(Preferences.pcScreenResolution, 0)
                compare(Preferences.pcScreenFps, 90)
                clickOption(rate, "0")
                compare(Preferences.pcScreenFps, 0)
            } finally {
                Preferences.pcScreenResolution = oldResolution
                Preferences.pcScreenFps = oldFps
            }
        }

        // #1808: only Windows needs a driver's monitor, which stays when nobody sees it.
        // Its row is there with a phone that has a desktop, and to turn it off without one.
        function test_the_phones_desktop_is_offered_with_a_phone_that_has_one() {
            addPhone()
            const page = make()
            page.openTarget("settings:screen")
            tryVerify(() => findChild(page, "phoneDesktopRow") !== null)
            const row = findChild(page, "phoneDesktopRow")
            verify(!row.visible)
            Mirror.desktopPhones = ["phone-1"]
            AppController.capsRevision++
            try {
                tryVerify(() => row.visible)
                compare(Preferences.phoneDesktop, false)
                Preferences.phoneDesktop = true
                Mirror.desktopPhones = []
                AppController.capsRevision++
                verify(row.visible, "it's on, so it can be turned off")
            } finally {
                Preferences.phoneDesktop = false
                Mirror.desktopPhones = []
            }
        }

        function test_the_extra_monitor_can_be_kept() {
            const page = make()
            waitForSections(page)
            page.showSection("screen")
            tryVerify(() => page.sectionItem("screen").visible)
            waitForPolish(root.Window.window)
            const row = findChild(page, "extraMonitorRow")
            verify(row !== null)
            compare(row.visible, Qt.platform.os === "windows")
            if (!row.visible)
                return
            compare(row.newKey, "extra-monitor")
            const toggle = findChild(row, "extraMonitorToggle")
            verify(toggle.checked)
            compare(toggle.label, row.title)
            toggle.toggled(false)
            compare(Preferences.extraMonitorFollows, false)
            tryCompare(toggle, "checked", false)
            Preferences.extraMonitorFollows = true
        }

        function test_the_system_can_be_asked_for_the_screens_again() {
            const page = make()
            waitForSections(page)
            page.showSection("screen")
            tryVerify(() => page.sectionItem("screen").visible)
            waitForPolish(root.Window.window)
            const row = findChild(page, "screensAgainRow")
            verify(row !== null)
            const found = () => page.findSettings(row.title).some((r) => r.item === row)
            try {
                verify(!row.visible, "only where the system has such a dialog")
                verify(!found())

                Prompts.screensAsked = true
                Prompts.screensChosen = true
                verify(row.visible)
                verify(found())
                const button = findChild(row, "screensAgainButton")
                verify(button.enabled)
                const before = row.description
                Prompts.pcMirrorActive = true
                compare(row.description, before)

                waitForPolish(root.Window.window)
                button.clicked()
                compare(Prompts.calls, ["forgetScreens"])
                verify(!button.enabled, "nothing left to forget")
                verify(Prompts.pcMirrorActive, "who looks now goes on")
                const shared = row.description
                verify(shared !== before)
                Prompts.pcMirrorCamera = true
                verify(row.description !== shared, "the webcam isn't one of the screens")
                const next = row.description
                Prompts.pcMirrorActive = false
                Prompts.pcMirrorCamera = false
                compare(row.description, next)

                Prompts.screensChosen = true
                verify(button.enabled, "chosen anew")
            } finally {
                Prompts.screensAsked = false
                Prompts.screensChosen = false
                Prompts.pcMirrorActive = false
                Prompts.pcMirrorCamera = false
                Prompts.calls = []
            }
        }

        // Nightly 5: in a section built in the background a choice had no
        // pill, its selected label kept the pill's color, and picking took
        // two clicks. One click picks, and the pill follows.
        function test_one_click_picks_a_choice_in_a_section_built_in_the_background() {
            NotificationList.apps = JSON.stringify([
                { app: "org.mozilla.fenix", name: "Firefox Nightly", icon: "", rule: "show" },
                { app: "com.whatsapp", name: "WhatsApp", icon: "", rule: "quiet" }
            ])
            addPhone()
            const page = make()
            waitForSections(page)

            page.showSection("appearance")
            waitForPolish(root.Window.window)
            const themes = ["hive", "bloom", "glass", "graphite", "fluent"]
            const looks = ["graphite", "hive", "fluent", "glass", "bloom"]
            for (let k = 0; k < looks.length; k++) {
                const theme = choiceWith(page, "appearance", themes)
                verify(theme !== null, "the Theme choice")
                verify(theme.selectedItem !== null && findChild(theme, "segmentedHighlight").visible,
                       "the pill shows before " + looks[k])
                clickOption(theme, looks[k])
                compare(Preferences.theme, looks[k], "one click picks " + looks[k])
                const after = choiceWith(page, "appearance", themes)
                compare(String(after.selectedItem.modelData.value), looks[k], "the pill moves to " + looks[k])
            }

            const modes = ["system", "light", "dark"]
            clickOption(choiceWith(page, "appearance", modes), "dark")
            compare(Preferences.colorMode, "dark", "one click picks Dark")
            clickOption(choiceWith(page, "appearance", modes), "light")
            compare(Preferences.colorMode, "light", "one click picks Light")

            page.showSection("notifications")
            waitForPolish(root.Window.window)
            const firefox = choiceWith(page, "notifications", ["show", "quiet", "hidden"])
            verify(firefox !== null, "the first app's choice")
            compare(firefox.value, "show")
            verify(firefox.selectedItem !== null && findChild(firefox, "segmentedHighlight").visible,
                   "the app's rule has its pill")
            clickOption(firefox, "hidden")
            compare(NotificationList.appRule("org.mozilla.fenix"), "hidden", "one click hides the app")
        }

        // The search's landing flash sits on its row: drawn around it, in
        // content coordinates, and showing.
        function flashOnRow(page, row) {
            const flash = findChild(page, "rowFlash")
            if (!flash || flash.opacity <= 0 || !row.visible)
                return false
            const pos = row.mapToItem(flash.parent, 0, 0)
            return Math.abs(flash.x - (pos.x - 6)) < 1 && Math.abs(flash.y - (pos.y - 4)) < 1
                && Math.abs(flash.width - (row.width + 12)) < 1 && Math.abs(flash.height - (row.height + 8)) < 1
        }

        function rowInView(page, row) {
            const flick = findChild(page, "settingsContent")
            const p = row.mapToItem(flick, 0, 0)
            return p.y >= -1 && p.y + Math.min(row.height, 48) <= flick.height + 1
        }

        function openFound(page, section, title) {
            page.searchQuery = title
            const hit = page.searchResults.find((r) => r.section === section && r.title === title)
            verify(hit !== undefined && hit.item !== null, title + " is found in " + section)
            page.openResult(hit)
            tryVerify(() => flashOnRow(page, hit.item), 3000, title + ": the flash lands on its row")
            verify(rowInView(page, hit.item), title + ": scrolled into view")
            return hit.item
        }

        function test_a_found_row_is_flashed_on_the_row_data() {
            return [
                { tag: "sections not built yet", wait: false, show: "" },
                { tag: "sections built in the background", wait: true, show: "" },
                { tag: "its section on screen", wait: true, show: "files" }
            ]
        }

        // Nightly 5: picking a result in a section that hadn't been shown
        // drew the flash a row too high, or out of sight: it was placed once,
        // before the rows above had settled.
        function test_a_found_row_is_flashed_on_the_row(data) {
            addPhone()
            Preferences.recordingsFolder = "C:/Users/me/Documents/NectarLink Recordings"
            const page = make()
            if (data.wait)
                waitForSections(page)
            if (data.show.length > 0) {
                page.showSection(data.show)
                waitForPolish(root.Window.window)
            }
            const found = [
                ["files", "Sync on Wi-Fi only"],
                ["files", "Synced folders"],
                ["photos", "Photo backup"],
                ["files", "Voice recordings"]
            ]
            for (let i = 0; i < found.length; i++) {
                const row = openFound(page, found[i][0], found[i][1])
                // And it stays on it while it shows.
                wait(250)
                if (findChild(page, "rowFlash").opacity > 0)
                    verify(flashOnRow(page, row), found[i][1] + ": still on its row")
            }
        }

        function test_search_flash_never_takes_a_row_in_the_column() {
            const page = make()
            waitForSections(page)
            page.showSection("files")
            waitForPolish(root.Window.window)
            const flick = findChild(page, "settingsContent")
            const flash = findChild(page, "rowFlash")
            const before = flick.contentHeight
            openFound(page, "files", "Synced folders")
            compare(flick.contentHeight, before)
            tryCompare(flash, "visible", false, 2500)
            compare(flick.contentHeight, before)
        }

        function test_the_flash_follows_its_row_when_rows_above_grow() {
            addPhone()
            Preferences.recordingsFolder = "C:/Users/me/Documents/NectarLink Recordings"
            const page = make()
            const row = openFound(page, "files", "Sync on Wi-Fi only")
            const flash = findChild(page, "rowFlash")
            const before = row.mapToItem(flash.parent, 0, 0).y
            // The Voice recordings row above it wraps onto more lines.
            Preferences.recordingsFolder = "C:/Users/me/Documents/" + "A Folder With A Long Name ".repeat(14)
            tryVerify(() => row.mapToItem(flash.parent, 0, 0).y > before + 10, 2000, "the rows above grew")
            tryVerify(() => flashOnRow(page, row), 2000, "the flash follows its row")
            verify(rowInView(page, row), "and the row stays in view")
        }

        function test_opening_builds_only_the_section_on_screen() {
            const page = make()
            // In the frame it opens: the shown section, and nothing else.
            verify(page.sectionItem("devices").loaded)
            for (let i = 1; i < sectionIds.length; i++)
                verify(!page.sectionItem(sectionIds[i]).loaded, sectionIds[i] + " waits for the first frame")
            waitForSections(page)
            // Picking a section shows rows that are there already.
            page.showSection("help")
            verify(page.sectionItem("help").bodyItem.visible)
        }

        function test_built_ahead_it_builds_the_rest_only_once_shown() {
            // Settings is built ahead in idle time (PageHost.preload), not shown.
            const page = createTemporaryObject(pageComponent, root, { active: false })
            verify(page, "SettingsPage loads with the stubs")
            verify(page.sectionItem("devices").loaded)
            wait(1000)
            for (let i = 1; i < sectionIds.length; i++)
                verify(!page.sectionItem(sectionIds[i]).loaded, sectionIds[i] + " waits until Settings is shown")
            page.active = true
            waitForSections(page)
        }

        function test_one_page_builds_only_the_open_sections() {
            Preferences.settingsLayout = "one_page"
            const page = make()
            for (let i = 0; i < sectionIds.length; i++) {
                const id = sectionIds[i]
                compare(page.sectionItem(id).loaded, page.sectionShown(id), id)
            }
            waitForSections(page)
        }

        function test_showing_a_section_builds_it_at_once() {
            const page = make()
            verify(!page.sectionItem("storage").loaded)
            page.showSection("storage")
            verify(page.sectionItem("storage").loaded, "built in the same frame, not in the background")
            verify(rowsOf(page, "storage").length > 0)
        }

        function test_search_waits_for_typing_but_not_for_enter_or_clear() {
            const page = make()
            const input = findChild(page, "settingsSearchInput")
            input.text = "ne"
            input.text = "nectar island"
            compare(page.searchQuery, "")
            tryCompare(page, "searchQuery", "nectar island")
            input.text = "quit"
            input.openFirst()
            compare(input.text, "")
            compare(page.searchQuery, "")
            input.text = "quit"
            input.text = ""
            wait(150)
            compare(page.searchResults.length, 0)
        }

        function test_search_builds_every_section_at_once() {
            const page = make()
            verify(!page.sectionItem("general").loaded)
            page.searchQuery = "nectar island"
            verify(page.searchResults.some((r) => r.section === "general" && r.title === "Nectar Island"),
                   "found before the background build reached it")
            for (let i = 0; i < sectionIds.length; i++)
                verify(page.sectionItem(sectionIds[i]).loaded, sectionIds[i])
        }

        function test_a_failed_trial_offers_the_download_page() {
            Updater.canUpdate = true
            const page = make()
            tryVerify(() => page.sectionItem("updates").loaded)
            const last = (byHand) => JSON.stringify({ version: "0.2.0", at: 1800000000, why: "It didn't run on this PC.", byHand: byHand })
            page.showSection("updates")
            const button = findChild(page, "downloadPageButton")
            verify(button)
            for (const byHand of [false, true]) {
                Updater.lastUpdate = last(byHand)
                compare(button.visible, byHand)
            }
            Updater.lastUpdate = ""
            Updater.canUpdate = false
        }

        // Installed without an administrator (#901): what needs one after all says so.
        function test_a_copy_for_one_account_offers_one_for_everyone() {
            const page = make()
            tryVerify(() => page.sectionItem("updates").loaded && page.sectionItem("camera").loaded)
            const row = findChild(page, "onlyMeRow")
            const camera = findChild(page, "cameraForEveryone")
            verify(row && camera)
            verify(!row.visible)
            Updater.onlyMe = true
            Webcam.addonNeedsProgramFiles = true
            page.showSection("updates")
            verify(row.visible)
            const before = Updater.installForEveryoneCalls
            findChild(page, "forEveryoneButton").clicked()
            compare(Updater.installForEveryoneCalls, before + 1)
            Updater.updateBusy = true
            verify(!findChild(page, "forEveryoneButton").enabled)
            Updater.updateBusy = false
            page.showSection("camera")
            tryCompare(camera, "visible", true)
            Webcam.addonNeedsProgramFiles = false
            Updater.onlyMe = false
            verify(!camera.visible)
        }

        function test_a_link_builds_its_section_at_once() {
            const page = make()
            verify(!page.sectionItem("clipboard").loaded)
            const row = page.findRow("clipboard", "sync-clipboard")
            verify(row !== null)
            compare(row.title, "Sync clipboard")
            // Quit NectarLink, at the foot of General.
            verify(!page.sectionItem("general").loaded)
            const quit = page.quitRow()
            verify(quit !== null)
            compare(quit.objectName, "quitFooter")
            verify(page.findSettings("quit").some((r) => r.section === "general" && r.item === quit))
        }

        function test_windows_mic_setup_data() {
            return [
                {tag: "new", state: "missing", action: "install"},
                {tag: "disabled", state: "blocked", action: "refresh"},
                {tag: "custom", state: "custom", action: "use"},
                {tag: "selected", state: "custom", action: "start phone-1"},
                {tag: "existing", state: "stock", action: "rename"},
                {tag: "restore", state: "named", action: "restore"}
            ]
        }

        function test_windows_mic_setup(data) {
            if (Qt.platform.os !== "windows") skip("Windows add-on")
            failOnWarning(/ReferenceError|TypeError/)
            addPhone()
            const page = make()
            page.showSection("sound")
            waitForSections(page)
            PhoneMic.micSetup = data.state
            PhoneMic.micRemovable = data.state === "named"
            if (data.tag === "selected") {
                PhoneMic.device = "phone-1"
                PhoneMic.micRender = "out-1"
                PhoneMic.output = "out-1"
            }
            PhoneMic.asked = []
            const open = findChild(page, "micSetupOpen")
            verify(open && open.enabled)
            open.clicked()
            const confirm = findChild(page, "micSetupConfirm")
            const rename = findChild(page, "micRename")
            tryVerify(() => confirm && confirm.visible)
            compare(findChild(page, "micRemove").visible, data.state === "named", "only one from NectarLink")
            compare(findChild(page, "micInstalledApps").visible, data.state !== "missing" && data.state !== "named")
            verify(findChild(page, "micLicence").visible)
            compare(PhoneMic.asked.length, 0)
            if (data.action === "rename" || data.action === "restore") {
                verify(rename.visible)
                rename.clicked()
            } else {
                verify(!rename.visible)
                confirm.clicked()
            }
            compare(PhoneMic.asked, [data.action])
            PhoneMic.micSetup = "missing"
            PhoneMic.micRemovable = false
            PhoneMic.micRender = ""
            PhoneMic.output = ""
            PhoneMic.device = ""
            PhoneMic.asked = []
        }

        function test_windows_mic_removal_cancel() {
            if (Qt.platform.os !== "windows") skip("Windows add-on")
            failOnWarning(/ReferenceError|TypeError/)
            addPhone()
            const page = make()
            page.showSection("sound")
            waitForSections(page)
            PhoneMic.micSetup = "named"
            PhoneMic.micRemovable = true
            PhoneMic.asked = []
            const open = findChild(page, "micSetupOpen")
            open.clicked()
            const remove = findChild(page, "micRemove")
            const confirm = findChild(page, "micSetupConfirm")
            tryVerify(() => remove && remove.visible && remove.enabled)
            const original = confirm.text
            PhoneMic.phase = "live"
            verify(!remove.enabled)
            PhoneMic.phase = "off"
            PhoneMic.setupBusy = true
            verify(!remove.enabled)
            PhoneMic.setupBusy = false
            verify(remove.enabled)
            remove.clicked()
            verify(!remove.visible && !findChild(page, "micRename").visible)
            verify(confirm.enabled && confirm.text !== original)
            compare(confirm.variant, "danger")
            compare(PhoneMic.asked.length, 0)
            findChild(page, "micSetupCancel").clicked()
            tryVerify(() => !findChild(page, "micSetupConfirm") || !findChild(page, "micSetupConfirm").visible)
            open.clicked()
            tryVerify(() => findChild(page, "micRemove") && findChild(page, "micRemove").visible)
            compare(findChild(page, "micSetupConfirm").text, original)
            compare(PhoneMic.asked.length, 0)
            findChild(page, "micRemove").clicked()
            const removal = findChild(page, "micSetupConfirm")
            PhoneMic.phase = "live"
            verify(!removal.enabled)
            PhoneMic.phase = "off"
            verify(removal.enabled)
            removal.clicked()
            compare(PhoneMic.asked, ["remove"])
            PhoneMic.asked = []
            PhoneMic.micSetup = "missing"
            PhoneMic.micRemovable = false
        }

        function test_windows_mic_setup_sends_to_vb_audio_data() {
            return [
                {tag: "nothing wrong", result: "", byHand: false, website: false, setUp: true},
                {tag: "no download", result: "download", byHand: false, website: true, setUp: true},
                {tag: "another package", result: "changed", byHand: false, website: true, setUp: true},
                {tag: "setup failed", result: "failed", byHand: false, website: true, setUp: true},
                {tag: "still open", result: "still", byHand: false, website: false, setUp: true},
                {tag: "Windows on ARM", result: "", byHand: true, website: true, setUp: false}
            ]
        }

        function test_windows_mic_setup_sends_to_vb_audio(data) {
            if (Qt.platform.os !== "windows") skip("Windows add-on")
            failOnWarning(/ReferenceError|TypeError/)
            addPhone()
            const page = make()
            page.showSection("sound")
            waitForSections(page)
            PhoneMic.setupResult = data.result
            PhoneMic.micByHand = data.byHand
            compare(findChild(page, "micWebsite").visible, data.website)
            compare(findChild(page, "micSetupOpen").visible, data.setUp)
            // Installed by hand, it's used like any other.
            PhoneMic.setupResult = ""
            PhoneMic.micSetup = "stock"
            verify(!findChild(page, "micWebsite").visible)
            verify(findChild(page, "micSetupOpen").visible)
            PhoneMic.micSetup = "missing"
            PhoneMic.micByHand = false
        }

        function test_sheets_and_file_dialogs_build_when_first_used() {
            failOnWarning(/ReferenceError/)
            failOnWarning(/TypeError/)
            addPhone()
            const page = make()
            const parts = onDemandParts(page)
            // 18 sheets, 6 folder pickers, the ring sound picker, the webcam video picker,
            // the texts and calls backup's save dialog (#755), and the settings file's
            // two dialogs and its import sheet (#1607).
            compare(parts.length, 32)
            for (let i = 0; i < parts.length; i++)
                compare(parts[i].item, null, "nothing built when Settings opens")
            for (let i = 0; i < parts.length; i++) {
                const part = parts[i].load()
                verify(part !== null, "builds when asked")
                compare(parts[i].load(), part, "and stays built")
            }
        }

        // A click on the chip, or on the switch in it, flipping it once is
        // tst_toggle's chip test: the same switch in the same kind of chip.
        function test_an_island_trigger_chip_is_one_target() {
            Preferences.nectarIsland = true
            Preferences.nectarIslandCalls = true
            const page = make()
            waitForSections(page)
            const chip = findChild(page, "triggerChip:calls")
            const inner = findChild(page, "triggerSwitch:calls")
            verify(chip && inner)
            verify(!inner.interactive, "the switch in it only shows it")
            verify(!inner.activeFocusOnTab)
            verify(inner.compact, "drawn small, not scaled")
            compare(inner.scale, 1)
            compare(chip.Accessible.role, Accessible.CheckBox)
            compare(chip.Accessible.checked, true)
            // From the keyboard, on the chip.
            chip.forceActiveFocus(Qt.TabFocusReason)
            verify(chip.activeFocus)
            keyClick(Qt.Key_Space)
            compare(Preferences.nectarIslandCalls, false)
            compare(chip.Accessible.checked, false)
            verify(!inner.shownOn)
            // And a screen reader's toggle.
            chip.Accessible.toggleAction()
            compare(Preferences.nectarIslandCalls, true)
            verify(inner.shownOn)
        }

        function test_turning_a_folder_sync_rule_on_keeps_its_row() {
            Preferences.folderSyncRulesJson = JSON.stringify([
                { id: "sync-1", phoneFolder: "DCIM", pcFolder: "C:/Photos", mode: "one_way_phone_to_pc", enabled: false },
                { id: "sync-2", phoneFolder: "Music", pcFolder: "C:/Music", mode: "two_way", enabled: true }
            ])
            const page = make()
            waitForSections(page)
            const first = findChild(page, "syncRuleToggle:sync-1")
            const second = findChild(page, "syncRuleToggle:sync-2")
            verify(first && second)
            verify(!first.checked)
            Preferences.setFolderSyncRuleEnabled("sync-1", true)
            compare(findChild(page, "syncRuleToggle:sync-1"), first, "the same switch, not a new one")
            compare(findChild(page, "syncRuleToggle:sync-2"), second, "and its neighbour")
            verify(first.checked)
            Preferences.folderSyncRulesJson = "[]"
        }

        // The phone side of a synced folder, picked by browsing the phone (#1358).
        function test_folder_sync_sheet_browses_the_phone_for_its_folder() {
            PhonePicker.reset()
            AppController.featureStates = { "files.browse_phone": { state: "available" } }
            AppController.capsRevision++
            const page = make()
            const sheet = findChild(page, "folderSyncSheet").load()
            sheet.openFor("phone-1")
            const browse = findChild(sheet, "folderSyncBrowse")
            const browser = findChild(sheet, "folderSyncPhoneBrowser")
            verify(browse.visible)
            verify(!browser.visible)
            browse.clicked()
            verify(browser.visible)
            compare(PhonePicker.opened, ["phone-1"])
            compare(PhonePicker.listed, [""])
            PhonePicker.fill("Android/media/com.whatsapp/WhatsApp", ["Media"])
            browser.choose()
            compare(sheet.picked, ["Android/media/com.whatsapp/WhatsApp"], "only what was picked")
            sheet.togglePhoneFolder("Download")
            verify(sheet.chips.indexOf("Android/media/com.whatsapp/WhatsApp") >= 0, "a browsed folder shows as a chip")
            compare(sheet.phoneFolders.length, 2)
            verify(browser.visible, "adding keeps the folders open for another")
            // Closing lets the listing go.
            sheet.close()
            compare(PhonePicker.closes, 1)
            verify(!sheet.browsing)

            // Editing has one folder: the browsed one takes the rule's place.
            sheet.openToEdit({ id: "sync-1", phoneId: "phone-1", phoneFolder: "Download", pcFolder: "C:/Down",
                               mode: "one_way_phone_to_pc", removeDeleted: false })
            browse.clicked()
            PhonePicker.fill("Documents/Notes", [])
            browser.choose()
            compare(sheet.picked, ["Documents/Notes"])
            verify(!sheet.browsing, "editing closes the folders once one is picked")
            sheet.close()

            // Without phone files there's no browsing, only the chips and the box.
            AppController.featureStates = { "files.browse_phone": { state: "locked" } }
            AppController.capsRevision++
            sheet.openFor("phone-1")
            verify(!browse.visible)
            sheet.close()
            AppController.featureStates = ({})
            AppController.capsRevision++
            PhonePicker.reset()
        }

        // Nothing is picked for the user, so no folder syncs unnoticed (#1717).
        function test_folder_sync_sheet_starts_with_no_folder_picked() {
            FolderSync.reset()
            Preferences.folderSyncRulesJson = "[]"
            const page = make()
            const sheet = findChild(page, "folderSyncSheet").load()
            const save = findChild(sheet, "folderSyncSave")
            const mode = findChild(sheet, "folderSyncMode")
            const preview = findChild(sheet, "folderSyncPreview")
            sheet.openFor("phone-1")
            compare(sheet.picked.length, 0)
            verify(sheet.chips.indexOf("DCIM/Camera") >= 0, "still one tap away")
            verify(!save.enabled)
            // Also with a PC folder chosen, and PC to phone.
            sheet.pcBase = "D:/MyFiles"
            mode.picked("one_way_pc_to_phone")
            verify(!save.enabled)
            verify(!preview.visible)
            sheet.togglePhoneFolder("Download")
            verify(save.enabled)
            verify(preview.visible)
            save.clicked()
            const rules = JSON.parse(Preferences.folderSyncRulesJson)
            compare(rules.map(r => r.phoneFolder), ["Download"])
            compare(rules[0].pcFolder, "D:/MyFiles")
            // Opened again: what was picked last time isn't either.
            sheet.openFor("phone-1")
            compare(sheet.picked.length, 0)
            verify(!save.enabled)
            sheet.close()
            Preferences.folderSyncRulesJson = "[]"
        }

        // Several phone folders into one PC folder, both ways, would mix.
        function test_folder_sync_sheet_says_why_folders_cant_share_one() {
            FolderSync.reset()
            Preferences.folderSyncRulesJson = "[]"
            const page = make()
            const sheet = findChild(page, "folderSyncSheet").load()
            sheet.openFor("phone-1")
            const save = findChild(sheet, "folderSyncSave")
            const problem = findChild(sheet, "folderSyncProblem")
            sheet.picked = ["DCIM/Camera", "Download"]
            sheet.pcBase = "D:/Phone"
            sheet.keepNames = false
            verify(save.enabled, "phone to PC only")
            sheet.mode = "two_way"
            compare(problem.text, FolderSync.clash)
            verify(problem.visible)
            verify(!save.enabled)
            sheet.keepNames = true
            verify(!problem.visible)
            save.clicked()
            const rules = JSON.parse(Preferences.folderSyncRulesJson)
            compare(rules.map(r => r.pcFolder), ["D:/Phone/Camera", "D:/Phone/Download"])
            Preferences.folderSyncRulesJson = "[]"
        }

        // Choosing an existing PC folder for one-way PC-to-phone sync uses that
        // folder directly instead of appending a new empty subfolder (#1717).
        function test_folder_sync_pc_to_phone_defaults_to_chosen_pc_folder() {
            FolderSync.reset()
            Preferences.folderSyncRulesJson = "[]"
            const page = make()
            const sheet = findChild(page, "folderSyncSheet").load()
            sheet.openFor("phone-1")
            const mode = findChild(sheet, "folderSyncMode")
            const keepNames = findChild(sheet, "folderSyncKeepNames")
            const save = findChild(sheet, "folderSyncSave")
            sheet.togglePhoneFolder("DCIM/Camera")
            sheet.pcBase = "D:/MyFiles"
            verify(sheet.keepNames, "phone to PC keeps each folder's name by default")
            compare(sheet.pcFolderFor("DCIM/Camera"), "D:/MyFiles/Camera")

            // Switching to PC to phone with one folder drops the automatic subfolder.
            mode.picked("one_way_pc_to_phone")
            verify(!sheet.keepNames)
            compare(sheet.pcFolderFor("DCIM/Camera"), "D:/MyFiles")
            // It says where the PC's files will go.
            verify(findChild(sheet, "folderSyncPreview").visible)
            compare(findChild(sheet, "folderSyncPreview:DCIM/Camera").text, "DCIM/Camera  ←  D:/MyFiles")

            // Adding a second phone folder restores subfolder separation so they don't mix.
            sheet.togglePhoneFolder("Download")
            verify(sheet.keepNames)
            const preview = findChild(sheet, "folderSyncPreview:DCIM/Camera")
            verify(preview !== null)
            compare(preview.text, "DCIM/Camera  ←  D:/MyFiles/Camera")

            // Removing the second folder returns to the chosen PC folder directly.
            sheet.togglePhoneFolder("Download")
            verify(!sheet.keepNames)
            compare(sheet.pcFolderFor("DCIM/Camera"), "D:/MyFiles")

            // An explicit user toggle is preserved across mode switches.
            keepNames.toggled(true)
            verify(sheet.keepNames)
            mode.picked("one_way_phone_to_pc")
            mode.picked("one_way_pc_to_phone")
            verify(sheet.keepNames)

            // Reopening resets the manual override and saves the direct folder.
            sheet.close()
            sheet.openFor("phone-1")
            sheet.togglePhoneFolder("DCIM/Camera")
            sheet.pcBase = "D:/MyFiles"
            mode.picked("one_way_pc_to_phone")
            verify(!sheet.keepNames)
            save.clicked()
            const rules = JSON.parse(Preferences.folderSyncRulesJson)
            compare(rules.length, 1)
            compare(rules[0].pcFolder, "D:/MyFiles")
            compare(rules[0].mode, "one_way_pc_to_phone")
            Preferences.folderSyncRulesJson = "[]"
        }

        // The phone was reset and paired as another, or removed.
        function test_folder_sync_rule_without_its_phone_gets_another() {
            FolderSync.reset()
            const rule = { id: "sync-1", phoneId: "gone", phoneFolder: "DCIM", pcFolder: "C:/Photos",
                           mode: "one_way_phone_to_pc", enabled: true }
            Preferences.folderSyncRulesJson = JSON.stringify([rule])
            FolderSync.notes = JSON.stringify({ "sync-1": { text: "Its phone isn't paired any more.", warn: true } })
            const page = make()
            waitForSections(page)
            const row = findChild(page, "syncRuleRow:sync-1")
            compare(row.reason, "Its phone isn't paired any more.")
            verify(!row.reasonMuted)

            const sheet = findChild(page, "folderSyncSheet").load()
            const save = findChild(sheet, "folderSyncSave")
            FolderSync.phones = JSON.stringify([{ id: "phone-1", name: "Pixel" }, { id: "phone-2", name: "Galaxy" }])
            sheet.openToEdit(rule)
            verify(sheet.phoneGone)
            verify(!save.enabled, "a phone has to be picked first")
            findChild(sheet, "folderSyncPhone:phone-2").clicked()
            verify(save.enabled)
            save.clicked()
            compare(FolderSync.movedRules, [["sync-1", "phone-2"]])

            // With one phone there's nothing to choose.
            FolderSync.phones = JSON.stringify([{ id: "phone-1", name: "Pixel" }])
            sheet.openToEdit(rule)
            compare(sheet.phoneId, "phone-1")
            verify(save.enabled)
            // A rule whose phone is there isn't asked about it.
            sheet.openToEdit(Object.assign({}, rule, { phoneId: "phone-1" }))
            verify(!sheet.phoneGone)
            verify(!findChild(sheet, "folderSyncPhones").visible)
            sheet.close()
            FolderSync.reset()
            Preferences.folderSyncRulesJson = "[]"
        }

        function test_contacts_backup_has_its_own_switch_and_rows() {
            const page = make()
            waitForSections(page)
            // Its own switch, beside the one for texts and calls (#1591).
            compare(page.featureRows.messages.map(r => r.toggle).join(), "messages,backup,contacts_backup")
            page.showSection("messages")
            const card = findChild(page, "contactsBackupCard")
            verify(card)
            verify(!card.visible, "nothing until a phone allows it")

            const phone = { id: "phone-1", name: "Pixel", online: true, allowed: true, exists: true,
                busy: false, lastBackup: 0, status: "Contacts: 312", note: "" }
            ContactsBackup.phones = JSON.stringify([phone, Object.assign({}, phone, { id: "phone-2", allowed: false, exists: false })])
            tryVerify(() => card.visible)
            verify(!findChild(page, "contactsBackup:phone-2"), "off, and nothing to show")
            compare(findChild(page, "contactsBackup:phone-1").description, "Contacts: 312")
            ContactsBackup.calls = []
            findChild(page, "contactsBackupNow:phone-1").clicked()
            findChild(page, "contactsBackupShow:phone-1").clicked()
            compare(ContactsBackup.calls.join(), "now:phone-1,show:phone-1")

            // Turned off since: the file can still be found, and nothing starts another.
            ContactsBackup.phones = JSON.stringify([Object.assign({}, phone, { allowed: false })])
            tryVerify(() => !findChild(page, "contactsBackupNow:phone-1").visible)
            verify(findChild(page, "contactsBackupShow:phone-1").visible)
            ContactsBackup.phones = "[]"
        }

        function test_folder_sync_interval_segmented_updates_preference() {
            Preferences.folderSyncIntervalSecs = 60
            const page = make()
            waitForSections(page)
            page.showSection("files")
            const seg = findChild(page, "folderSyncIntervalSegmented")
            verify(seg)
            compare(seg.value, "60")
            // The shortest is 5 s (#1599), and the row says what it costs.
            compare(seg.options.map(o => o.value).join(), "5,15,30,60,300,900")
            seg.picked("5")
            compare(Preferences.folderSyncIntervalSecs, 5)
            compare(seg.selectedIndex, 0)
            seg.picked("15")
            compare(Preferences.folderSyncIntervalSecs, 15)
            compare(seg.value, "15")
            seg.picked("900")
            compare(Preferences.folderSyncIntervalSecs, 900)
            compare(seg.value, "900")
            Preferences.folderSyncIntervalSecs = 60
        }

        function test_folder_sync_ignore_patterns_presets_validation_and_dotfiles() {
            Preferences.folderSyncRulesJson = "[]"
            const page = make()
            waitForSections(page)
            page.showSection("files")
            const sheet = findChild(page, "folderSyncSheet").load()
            sheet.openFor("phone-1")

            const input = findChild(sheet, "folderSyncIgnoreInput")
            const errTxt = findChild(sheet, "folderSyncIgnoreError")
            const dotToggle = findChild(sheet, "folderSyncIncludeDotfiles")
            const buildChip = findChild(sheet, "folderSyncPreset:build")
            const osChip = findChild(sheet, "folderSyncPreset:os")
            const saveBtn = findChild(sheet, "folderSyncSave")
            verify(input && errTxt && dotToggle && buildChip && osChip && saveBtn)

            sheet.togglePhoneFolder("DCIM/Camera")
            // Defaults match previous behaviour: no patterns, dotfiles excluded.
            compare(sheet.ignorePatternsText, "")
            compare(sheet.includeDotfiles, false)
            verify(!errTxt.visible)
            verify(saveBtn.enabled)

            // Preset chips add and toggle off their patterns.
            verify(!buildChip.selected)
            buildChip.clicked()
            verify(buildChip.selected)
            verify(sheet.ignorePatternsText.indexOf("build/") >= 0)
            verify(sheet.ignorePatternsText.indexOf("node_modules/") >= 0)
            osChip.clicked()
            verify(osChip.selected)
            verify(sheet.ignorePatternsText.indexOf("Thumbs.db") >= 0)
            buildChip.clicked()
            verify(!buildChip.selected)
            verify(sheet.ignorePatternsText.indexOf("build/") < 0)
            verify(sheet.ignorePatternsText.indexOf("Thumbs.db") >= 0, "other preset kept")

            // Invalid glob syntax shows error and blocks saving.
            input.text = "/build\n[unclosed"
            verify(errTxt.visible)
            verify(errTxt.text.indexOf("2") >= 0)
            verify(!saveBtn.enabled)

            // Valid Rime patterns + dotfiles toggle save cleanly.
            input.text = "/build\n*.userdb\n!.rime.yaml"
            verify(!errTxt.visible)
            verify(saveBtn.enabled)
            dotToggle.toggled(true)
            compare(sheet.includeDotfiles, true)
            saveBtn.clicked()

            const saved = JSON.parse(Preferences.folderSyncRulesJson)
            compare(saved.length, 1)
            compare(saved[0].ignorePatterns, ["/build", "*.userdb", "!.rime.yaml"])
            compare(saved[0].includeDotfiles, true)

            // Row description summarizes ignore patterns and dotfile inclusion.
            const row = findChild(page, "syncRuleRow:" + saved[0].id)
            verify(row)
            verify(row.description.indexOf("3 ignore pattern") >= 0)
            verify(row.description.indexOf("dotfiles included") >= 0)

            // Editing loads existing patterns and dotfile switch and updates them.
            sheet.openToEdit(saved[0])
            compare(sheet.ignorePatternsText, "/build\n*.userdb\n!.rime.yaml")
            compare(sheet.includeDotfiles, true)
            input.text = "*.tmp"
            dotToggle.toggled(false)
            saveBtn.clicked()

            const updated = JSON.parse(Preferences.folderSyncRulesJson)
            compare(updated[0].ignorePatterns, ["*.tmp"])
            compare(updated[0].includeDotfiles, false)
            verify(row.description.indexOf("1 ignore pattern") >= 0)
            verify(row.description.indexOf("dotfiles included") < 0)

            Preferences.folderSyncRulesJson = "[]"
        }

        function test_smaller_copied_photo_png_toggle_is_linux_only_and_updates_preference() {
            Preferences.smallerCopiedPhotoPng = false
            const page = make()
            waitForSections(page)
            page.showSection("clipboard")
            const row = findChild(page, "smallerCopiedPhotoPngRow")
            const toggle = findChild(page, "smallerCopiedPhotoPngToggle")
            verify(row && toggle)
            compare(row.visible, Qt.platform.os === "linux")
            compare(toggle.checked, false)
            toggle.toggled(true)
            compare(Preferences.smallerCopiedPhotoPng, true)
            compare(toggle.checked, true)
            Preferences.smallerCopiedPhotoPng = false
        }

        function test_turning_an_automation_rule_off_keeps_its_row() {
            Preferences.automationRulesJson = JSON.stringify([
                { id: "auto-1", trigger: "call_ringing", actionKind: "pause_pc_media", actionArg: "", enabled: true }
            ])
            const page = make()
            waitForSections(page)
            const rule = findChild(page, "automationRuleToggle:auto-1")
            verify(rule)
            Preferences.setAutomationRuleEnabled("auto-1", false)
            compare(findChild(page, "automationRuleToggle:auto-1"), rule)
            verify(!rule.checked)
            Preferences.automationRulesJson = "[]"
        }

        function test_shortcuts_the_desktop_keeps_are_shown_and_changed_there() {
            const page = make()
            waitForSections(page)
            page.showSection("shortcuts")
            verify(!findChild(page, "desktopShortcut:shelf"), "the app's own fields")
            Preferences.desktopShortcutsJson = JSON.stringify({ keys: { shelf: "Meta+S", "take-photo": "" }, canChange: true })
            const shelf = findChild(page, "desktopShortcut:shelf")
            verify(shelf)
            compare(shelf.text, "Meta+S")
            compare(findChild(page, "desktopShortcut:take-photo").text, "No key")
            const change = findChild(page, "changeDesktopShortcuts")
            verify(change.visible)
            Preferences.shortcutChangesAsked = 0
            change.clicked()
            compare(Preferences.shortcutChangesAsked, 1)
            Preferences.desktopShortcutsJson = JSON.stringify({ keys: {}, canChange: false })
            verify(!change.visible)
            Preferences.desktopShortcutsJson = ""
            tryVerify(() => !findChild(page, "desktopShortcut:shelf"))
        }

        function test_lock_phone_is_off_on_the_desktop_until_turned_on() {
            Preferences.lockPhoneHotkey = ""
            const page = make()
            waitForSections(page)
            page.showSection("shortcuts")
            Preferences.desktopShortcutsJson = JSON.stringify({ keys: { "lock-phone": "Meta+P" }, canChange: true })
            const toggle = findChild(page, "desktopShortcutToggle:lock-phone")
            verify(toggle && !toggle.checked)
            verify(!findChild(page, "desktopShortcutToggle:shelf").visible, "the others are always on")
            verify(!findChild(page, "desktopShortcut:lock-phone").visible, "a key the desktop kept does nothing")
            toggle.toggled(true)
            verify(Preferences.lockPhoneHotkey.length > 0, "asked for with a key")
            compare(findChild(page, "desktopShortcut:lock-phone").text, "Meta+P", "the desktop's counts")
            toggle.toggled(false)
            compare(Preferences.lockPhoneHotkey, "")
            Preferences.desktopShortcutsJson = ""
        }

        function test_shortcuts_for_the_phone_beside_the_pc() {
            if (Qt.platform.os === "osx")
                skip("macOS has no global shortcuts")
            const page = make()
            waitForSections(page)
            page.showSection("shortcuts")
            const lock = findChild(page, "lockPhoneHotkey")
            compare(lock.value, "", "no keys until they're set")
            verify(findChild(lock, "hotkeyNone").visible)
            Preferences.shelfHotkey = "Ctrl+Alt+S"
            lock.recorded("Ctrl+Alt+S")
            compare(Preferences.lockPhoneHotkey, "Ctrl+Alt+S")
            verify(lock.problem.indexOf("Shelf") >= 0, lock.problem)
            verify(findChild(page, "shelfHotkey").problem.indexOf("Lock phone") >= 0, "both rows say so")
            lock.recorded("Ctrl+Alt+K")
            compare(lock.problem, "")
            // The rest only where the mouse goes to a phone.
            const switchField = findChild(page, "besideSwitchHotkey")
            compare(switchField.parent.parent.visible, Qt.platform.os === "windows")
            const topField = findChild(page, "besideTopHotkey")
            compare(topField.parent.parent.visible, Qt.platform.os === "windows")
            topField.recorded("Ctrl+Alt+U")
            compare(Preferences.besideTopHotkey, "Ctrl+Alt+U")
            Preferences.besideTopHotkey = ""
            Preferences.besideSwitchHotkey = "Ctrl+Alt+K"
            compare(lock.problem.length > 0, Qt.platform.os === "windows")
            Preferences.besideSwitchHotkey = ""
            Preferences.lockPhoneHotkey = ""
            Preferences.shelfHotkey = ""
        }

        // Local mode (Discussion #432): one switch for every device, and a shortcut on Windows.
        function test_the_mouse_can_be_kept_on_this_pc() {
            AppController.sendsMouseForTest = true
            addPhone()
            Preferences.besidePlaces = JSON.stringify([{ device: "phone-1", side: "right", monitor: "" }])
            Preferences.mouseStaysHere = false
            const page = make()
            page.showSection("control")
            tryVerify(() => page.sectionItem("control").loaded)
            const stays = findChild(page, "besideMouseStays")
            verify(stays !== null)
            verify(!stays.checked, "it goes over as ever")
            stays.toggled(true)
            compare(Preferences.mouseStaysHere, true)
            // As the shortcut does it.
            Preferences.mouseStaysHere = false
            verify(!stays.checked)
            page.showSection("shortcuts")
            tryVerify(() => findChild(page, "mouseStaysHotkey") !== null)
            const field = findChild(page, "mouseStaysHotkey")
            compare(field.value, "", "no keys until they're set")
            field.recorded("Ctrl+Alt+L")
            compare(Preferences.mouseStaysHotkey, "Ctrl+Alt+L")
            Preferences.mouseStaysHotkey = ""
            Preferences.besidePlaces = "[]"
        }

        // #1878
        function test_a_saved_adb_command_gets_keys_of_its_own() {
            if (Qt.platform.os === "osx")
                skip("macOS has no global shortcuts")
            AdbCommands.reset()
            AdbCommands.saved = JSON.stringify([
                { id: "adb-1", name: "Update", command: "", commands: ["push a /sdcard", "reboot"] },
                { id: "adb-2", name: "Restart", command: "reboot" }
            ])
            const page = make()
            waitForSections(page)
            page.showSection("shortcuts")
            const card = findChild(page, "adbShortcuts")
            verify(!card.visible, "nothing of it while adb commands are off")
            AdbCommands.enabled = true
            tryVerify(() => card.visible)
            tryVerify(() => findChild(card, "adbShortcut:adb-1") !== null)
            const update = findChild(card, "adbShortcut:adb-1")
            const restart = findChild(card, "adbShortcut:adb-2")
            compare([update.value, restart.value], ["", ""])
            update.recorded("Ctrl+Alt+1")
            compare(JSON.parse(AdbCommands.saved)[0].keys, "Ctrl+Alt+1")
            tryCompare(update, "value", "Ctrl+Alt+1")
            compare(update.problem, "")
            // The same keys twice are said on both, here and at the app's others.
            restart.recorded("Ctrl+Alt+1")
            tryVerify(() => update.problem.indexOf("Restart") >= 0)
            verify(restart.problem.indexOf("Update") >= 0, restart.problem)
            restart.recorded("Ctrl+Alt+S")
            Preferences.shelfHotkey = "Ctrl+Alt+S"
            tryVerify(() => restart.problem.indexOf("Shelf") >= 0)
            verify(findChild(page, "shelfHotkey").problem.indexOf("Restart") >= 0)
            Preferences.shelfHotkey = ""

            // Where the desktop keeps the keys, each has a switch.
            Preferences.desktopShortcutsJson = JSON.stringify({ keys: { "adb-1": "Meta+U" }, canChange: true })
            verify(!update.visible)
            compare(findChild(card, "adbDesktopKey:adb-1").text, "Meta+U")
            const toggle = findChild(card, "adbDesktopToggle:adb-1")
            verify(toggle.checked)
            toggle.toggled(false)
            compare(JSON.parse(AdbCommands.saved)[0].keys, "")
            toggle.toggled(true)
            verify(JSON.parse(AdbCommands.saved)[0].keys.length > 0, "asked for with a key")
            Preferences.desktopShortcutsJson = ""
            AdbCommands.reset()
            tryVerify(() => !card.visible)
        }

        function test_shortcuts_for_the_phones_buttons_have_no_keys_at_first() {
            const page = make()
            waitForSections(page)
            page.showSection("shortcuts")
            const back = findChild(page, "mirrorBackHotkey")
            verify(back && back.visible, "on every system")
            compare(back.value, "")
            back.recorded("Alt+B")
            compare(Preferences.mirrorBackHotkey, "Alt+B")
            compare(back.problem, "")
            const home = findChild(page, "mirrorHomeHotkey")
            home.recorded("Alt+B")
            verify(home.problem.length > 0 && back.problem.length > 0, "both rows say so")
            home.recorded("Ctrl+Shift+C")
            verify(home.problem.length > 0, "the window has that one already")
            Preferences.mirrorHomeHotkey = ""
            Preferences.mirrorBackHotkey = ""
        }

        function test_a_lock_rule_that_cant_run_here_says_so() {
            Preferences.canTell = false
            Preferences.automationRulesJson = JSON.stringify([
                { id: "auto-1", trigger: "phone_moved_away", actionKind: "lock_pc", actionArg: "", enabled: true },
                { id: "auto-2", trigger: "phone_disconnected", actionKind: "lock_pc", actionArg: "", enabled: true }
            ])
            const page = make()
            waitForSections(page)
            const rowOf = (id) => findChild(page, "automationRuleToggle:" + id).parent.parent.parent
            verify(rowOf("auto-1").reason.length > 0)
            compare(rowOf("auto-2").reason, "")
            Preferences.canTell = true
            Preferences.automationRulesJson = "[]"
        }

        function test_an_automation_rule_can_be_for_one_phone() {
            addPhone()
            addPhone({ deviceId: "pc", name: "Office PC", kind: "desktop", os: "windows" })
            Preferences.automationRulesJson = JSON.stringify([
                { id: "auto-1", trigger: "phone_disconnected", actionKind: "lock_pc", actionArg: "", enabled: true }
            ])
            const page = make()
            waitForSections(page)
            const picker = findChild(page, "automationRulePhone:auto-1")
            verify(picker)
            const row = picker.parent.parent
            verify(!row.shown, "one phone: nothing to choose")

            addPhone({ deviceId: "p2", name: "Galaxy" })
            tryVerify(() => row.shown)
            compare(picker.options.map((o) => o.label), ["Any phone", "Pixel 9", "Galaxy"])
            compare(picker.value, "")
            picker.picked("p2")
            compare(JSON.parse(Preferences.automationRulesJson)[0].device, "p2")
            compare(picker.value, "p2")
            compare(row.reason, "")

            // Unpaired: said, not silently dead.
            DeviceList.remove(2)
            DeviceList.revision++
            tryVerify(() => row.gone)
            verify(row.reason.length > 0)
            Preferences.automationRulesJson = "[]"
        }

        function test_an_automation_rule_of_your_own() {
            Preferences.automationRulesJson = "[]"
            DeckController.pagesJson = JSON.stringify([{ id: "p", name: "Main", tiles: [{ id: "t-1", label: "Spotify" }] }])
            const page = make()
            waitForSections(page)
            page.showSection("shortcuts")
            const at = (name) => findChild(page, name)
            verify(at("automationRuleNew"))
            at("automationRuleNew").clicked()
            verify(at("automationRuleAdd").enabled, "it starts as a rule that can run")
            verify(at("automationRuleWhen").options.every((o) => o.label.length > 0 && o.label.indexOf("_") < 0))

            at("automationRuleWhen").picked("charging_started")
            at("automationRuleDo").picked("run_command")
            verify(!at("automationRuleAdd").enabled, "no command yet")
            at("automationRuleCommand").text = " calc "
            verify(at("automationRuleAdd").enabled)
            at("automationRuleDo").picked("deck_tile")
            verify(!at("automationRuleAdd").enabled, "no tile yet")
            at("automationRuleTile").picked("t-1")
            at("automationRuleAdd").clicked()

            const rules = JSON.parse(Preferences.automationRulesJson)
            compare(rules.length, 1)
            compare([rules[0].trigger, rules[0].actionKind, rules[0].actionArg], ["charging_started", "deck_tile", "t-1"])
            compare(rules[0].device, undefined, "any phone")
            verify(!at("automationRulePhone:new").parent.parent.visible, "one phone at most: nothing to choose")
            const row = firstIn(page, (i) => i.description === "Spotify")
            verify(row, "the rule names its tile")

            addPhone()
            addPhone({ deviceId: "p2", name: "Galaxy" })
            at("automationRuleNew").clicked()
            tryVerify(() => at("automationRulePhone:new").parent.parent.visible)
            at("automationRulePhone:new").picked("p2")
            at("automationRuleAdd").clicked()
            compare(JSON.parse(Preferences.automationRulesJson)[1].device, "p2")
            const saved = at("automationRulePhone:" + JSON.parse(Preferences.automationRulesJson)[1].id)
            compare(saved.value, "p2", "the same picker, under the rule")
            Preferences.automationRulesJson = "[]"
            DeckController.pagesJson = "[]"
        }

        function test_a_rule_runs_a_saved_adb_command_only_while_theyre_on() {
            AdbCommands.reset()
            Preferences.automationRulesJson = "[]"
            const page = make()
            waitForSections(page)
            page.showSection("shortcuts")
            const at = (name) => findChild(page, name)
            at("automationRuleNew").clicked()
            const offered = () => at("automationRuleDo").options.some((o) => o.value === "adb_command")
            verify(!offered(), "off")
            AdbCommands.enabled = true
            verify(offered())
            at("automationRuleDo").picked("adb_command")
            verify(!at("automationRuleAdd").enabled, "none saved")
            AdbCommands.saved = JSON.stringify([{ id: "adb-1", name: "Dim the screen", command: "shell x" }])
            at("automationRuleAdbCommand").picked("adb-1")
            at("automationRuleAdd").clicked()
            const rule = JSON.parse(Preferences.automationRulesJson)[0]
            compare([rule.actionKind, rule.actionArg], ["adb_command", "adb-1"])
            const row = firstIn(page, (i) => i.description === "Dim the screen")
            verify(row, "the rule names its command")
            compare(row.reason, "")
            AdbCommands.enabled = false
            verify(row.reason.length > 0, "off, so it does nothing")
            AdbCommands.saved = "[]"
            verify(row.description !== "Dim the screen" && row.description.length > 0, "gone")
            Preferences.automationRulesJson = "[]"
            AdbCommands.reset()
        }

        // The first item under `item` that `match` picks, depth first.
        function firstIn(item, match) {
            if (!item)
                return null
            if (match(item))
                return item
            const kids = item.children || []
            for (let i = 0; i < kids.length; i++) {
                const found = firstIn(kids[i], match)
                if (found)
                    return found
            }
            return null
        }

        // The chat notes period picked on its row, and the sheet that asks
        // first, if one opened.
        function pickChatRetention(page, days) {
            page.showSection("storage")
            const row = findChild(page, "chatRetention")
            verify(row, "the chat notes row is in Storage")
            const choice = firstIn(row, (it) => it.options !== undefined && typeof it.picked === "function")
            verify(choice)
            choice.picked(days)
            const asking = onDemandParts(page).filter((p) => p.item !== null && p.item.opened)
            return asking.length > 0 ? asking[0].item : null
        }

        function test_where_the_key_is_shows_only_where_it_can_differ() {
            const page = make()
            page.showSection("storage")
            const row = findChild(page, "keyPlace")
            verify(!row.visible, "nothing to switch on Windows and macOS, or without a keyring")
            const said = []
            const toggle = findChild(row, "keyringSwitch")
            for (const place of ["file", "afterRestart", "keyring", "leaving"]) {
                Diagnostics.keyPlace = place
                verify(row.visible)
                compare(toggle.checked, place === "afterRestart" || place === "keyring", place)
                verify(said.indexOf(row.description) < 0, place)
                said.push(row.description)
            }
            Diagnostics.keyringCalls = []
            toggle.toggled(true)
            toggle.toggled(false)
            compare(Diagnostics.keyringCalls, [true, false])
            Diagnostics.keyPlace = ""
        }

        // Where a phone is mounted on Linux (#1835).
        function test_the_phones_folder_says_where_it_is() {
            const page = make()
            page.showSection("files")
            const row = findChild(page, "phonesFolderRow")
            const reset = findChild(row, "resetPhonesFolder")
            compare(row.visible, Qt.platform.os === "linux")
            Preferences.phonesFolder = "/home/me/Nectarlink"
            verify(row.description.indexOf("/home/me/Nectarlink") === 0, row.description)
            verify(!reset.visible)
            Preferences.phonesFolderIsDefault = false
            Preferences.phonesFolder = "/mnt/phones"
            compare(row.description, "/mnt/phones")
            compare(reset.visible, row.visible)
            Preferences.phonesFolder = "/home/me/Nectarlink"
            Preferences.phonesFolderUnavailable = true
            verify(row.description.indexOf("isn't available") > 0, row.description)
            // What's missing comes first: without it the phone is in neither folder.
            Preferences.phonesFolderNeeds = "Install fuse3"
            compare(row.description, "Install fuse3")
            Preferences.phonesFolderNeeds = ""
            Preferences.phonesFolderUnavailable = false
            Preferences.phonesFolderIsDefault = true
            Preferences.phonesFolder = ""
        }

        // Files opened in the phone's folder in File Explorer (#1866).
        function test_opened_phone_files_can_give_their_space_back() {
            const page = make()
            page.showSection("storage")
            const row = findChild(page, "phoneCopies")
            const button = findChild(row, "freePhoneCopies")
            compare(row.visible, Qt.platform.os === "windows", "elsewhere nothing stays here")
            Diagnostics.dataRetentionSummary = "{}"
            verify(!button.visible, "nothing to give back")
            const none = row.description
            Diagnostics.dataRetentionSummary = JSON.stringify({ phoneCopies: 1, phoneCopyBytes: 2048 })
            const one = row.description
            Diagnostics.dataRetentionSummary = JSON.stringify({ phoneCopies: 12, phoneCopyBytes: 5000000 })
            verify(none !== one && one !== row.description, row.description)
            compare(row.description.indexOf("%"), -1, row.description)
            compare(button.visible, row.visible)
            const before = Diagnostics.freePhoneCopiesCalls
            button.clicked()
            compare(Diagnostics.freePhoneCopiesCalls, before + 1)
            Diagnostics.dataRetentionSummary = ""
        }

        function test_a_shorter_chat_notes_period_asks_first_with_the_count() {
            Preferences.chatRetentionDays = 30
            Preferences.chatNotesToDelete = 3
            const page = make()
            const sheet = pickChatRetention(page, "7")
            compare(Preferences.chatNotesAskedDays, 7)
            verify(sheet, "it asks before deleting")
            compare(sheet.title, "Delete 3 chat notes?")
            verify(sheet.detail.indexOf("older than a week") >= 0)
            compare(Preferences.chatRetentionDays, 30, "nothing changes while it asks")
            // Cancel keeps the old period.
            firstIn(sheet, (it) => it.text === "Cancel" && typeof it.clicked === "function").clicked()
            verify(!sheet.opened)
            compare(Preferences.chatRetentionDays, 30)
            // Delete sets it.
            compare(pickChatRetention(page, "7"), sheet)
            firstIn(sheet, (it) => it.text === "Delete" && typeof it.clicked === "function").clicked()
            verify(!sheet.opened)
            compare(Preferences.chatRetentionDays, 7)
        }

        function test_starting_empty_asks_once_and_then_takes_each_kind() {
            Preferences.startEmpty = ""
            const page = make()
            page.showSection("storage")
            const toggle = findChild(page, "startEmptySwitch")
            const kinds = findChild(page, "startEmptyKinds")
            verify(!toggle.checked && !kinds.visible)
            const asking = () => {
                const open = onDemandParts(page).filter((p) => p.item !== null && p.item.opened)
                return open.length > 0 ? open[0].item : null
            }
            toggle.toggled(true)
            let sheet = asking()
            verify(sheet, "it asks before it deletes anything")
            for (const kind of ["clipboard history", "transfer history", "chats", "notification history", "Timeline"])
                verify(sheet.detail.indexOf(kind) >= 0, kind)
            firstIn(sheet, (it) => it.text === "Cancel" && typeof it.clicked === "function").clicked()
            compare(Preferences.startEmpty, "")
            verify(!toggle.shownOn)

            toggle.toggled(true)
            sheet = asking()
            firstIn(sheet, (it) => it.text === "Turn on" && typeof it.clicked === "function").clicked()
            compare(Preferences.startEmpty, "clipboard,transfers,chats,notifications,timeline")
            verify(toggle.checked && kinds.visible)
            const chip = (key) => findChild(kinds, "startEmpty:" + key)
            for (const key of ["clipboard", "transfers", "chats", "notifications", "timeline"])
                verify(chip(key).selected, key)

            chip("timeline").clicked()
            verify(!chip("timeline").selected)
            compare(Preferences.startEmpty, "clipboard,transfers,chats,notifications")
            chip("timeline").clicked()
            verify(chip("timeline").selected)
            verify(!asking(), "a kind doesn't ask again")

            for (const key of ["clipboard", "transfers", "chats", "notifications", "timeline"])
                chip(key).clicked()
            compare(Preferences.startEmpty, "")
            verify(!toggle.checked, "with nothing to clear it's off")
        }

        function test_turning_chat_notes_period_on_asks_with_one_note_or_an_unknown_count() {
            Preferences.chatRetentionDays = 0
            Preferences.chatNotesToDelete = 1
            const page = make()
            let sheet = pickChatRetention(page, "1")
            verify(sheet)
            compare(sheet.title, "Delete 1 chat note?")
            verify(sheet.detail.indexOf("older than a day") >= 0)
            sheet.close()
            // The count can't be read: it still asks, without a number.
            Preferences.chatNotesToDelete = -1
            sheet = pickChatRetention(page, "30")
            verify(sheet)
            compare(sheet.title, "Delete older chat notes?")
            verify(sheet.detail.indexOf("older than 30 days") >= 0)
            sheet.close()
            compare(Preferences.chatRetentionDays, 0)
        }

        // A clipboard history limit picked on its row, and the sheet that asks
        // first, if one opened.
        function pickClipLimit(page, rowName, value) {
            page.showSection("clipboard")
            const choice = findChild(page, rowName)
            verify(choice, rowName + " is in Clipboard")
            choice.picked(value)
            const asking = onDemandParts(page).filter((p) => p.item !== null && p.item.opened)
            return asking.length > 0 ? asking[0].item : null
        }

        function test_a_tighter_clipboard_limit_asks_first_with_the_count() {
            ClipboardOverlays.applyClipboardHistoryPolicy(false, 100, 604800)
            ClipboardOverlays.clipsToDelete = 40
            const page = make()
            const sheet = pickClipLimit(page, "clipboardMaxItems", "50")
            compare(ClipboardOverlays.clipLimitsAsked, [50, 604800])
            verify(sheet, "it asks before deleting")
            compare(sheet.title, "Delete 40 clips?")
            compare(JSON.parse(ClipboardOverlays.clipboardHistoryPolicy).items, 100, "nothing changes while it asks")
            firstIn(sheet, (it) => it.text === "Cancel" && typeof it.clicked === "function").clicked()
            compare(JSON.parse(ClipboardOverlays.clipboardHistoryPolicy).items, 100)
            // Delete applies it, keeping the age limit and incognito.
            ClipboardOverlays.clipsToDelete = 1
            const again = pickClipLimit(page, "clipboardRetention", "3600")
            compare(again.title, "Delete 1 clip?")
            firstIn(again, (it) => it.text === "Delete" && typeof it.clicked === "function").clicked()
            compare(JSON.parse(ClipboardOverlays.clipboardHistoryPolicy),
                    { incognito: false, items: 100, seconds: 3600, until: 0 })
            ClipboardOverlays.clipsToDelete = 0
            ClipboardOverlays.applyClipboardHistoryPolicy(false, 50, 604800)
        }

        function test_a_clipboard_limit_that_deletes_nothing_applies_at_once() {
            ClipboardOverlays.applyClipboardHistoryPolicy(true, 50, 604800)
            ClipboardOverlays.clipsToDelete = 0
            const page = make()
            compare(pickClipLimit(page, "clipboardRetention", "0"), null)
            compare(JSON.parse(ClipboardOverlays.clipboardHistoryPolicy),
                    { incognito: true, items: 50, seconds: 0, until: 0 })
            ClipboardOverlays.applyClipboardHistoryPolicy(false, 50, 604800)
        }

        // Settings to a file and back (#1607): General has the row, and
        // importing says what the file changes and leaves out before it asks.
        function test_importing_settings_asks_first_and_says_what_is_left_out() {
            const page = make()
            page.showSection("general")
            verify(findChild(page, "settingsFileRow"), "the row is in General")
            verify(findChild(page, "exportSettingsButton"))
            verify(findChild(page, "importSettingsButton"))
            Preferences.settingsImports = []
            Preferences.settingsFileReport = JSON.stringify({ ok: true, error: "", applied: 4, changed: 3,
                skipped: ["obsPassword", "not a name"], later: ["somethingNew"], excluded: 1 })
            page.askToImport("file:///C:/Users/me/NectarLink settings.json")
            const sheet = onDemandParts(page).map((p) => p.item).find((it) => it && it.objectName === "settingsImportSheet")
            verify(sheet && sheet.opened, "it asks first")
            compare(findChild(sheet, "settingsImportDetail").text, "Settings it changes: 3. The rest stay as they are.")
            const skipped = findChild(sheet, "settingsImportSkipped")
            verify(skipped.visible)
            compare(skipped.text, "Left out: obsPassword, not a name")
            const later = findChild(sheet, "settingsImportLater")
            verify(later.visible)
            compare(later.text, "Kept for a newer version: somethingNew")
            verify(!findChild(sheet, "settingsImportDeletes").visible, "nothing is kept for less time")
            compare(Preferences.settingsImports.length, 0, "nothing changes while it asks")
            const confirm = findChild(sheet, "settingsImportConfirm")
            verify(confirm.visible)
            confirm.clicked()
            compare(Preferences.settingsImports, ["file:///C:/Users/me/NectarLink settings.json"])
            verify(!sheet.opened)

            // A file that isn't settings says why, and offers nothing to import.
            Preferences.settingsFileReport = JSON.stringify({ ok: false, error: "This isn't a NectarLink settings file.",
                applied: 0, changed: 0, skipped: [], excluded: 0 })
            page.askToImport("file:///C:/Users/me/notes.json")
            verify(sheet.opened)
            compare(findChild(sheet, "settingsImportDetail").text, "This isn't a NectarLink settings file.")
            verify(!findChild(sheet, "settingsImportConfirm").visible)
            verify(!findChild(sheet, "settingsImportSkipped").visible)
            verify(!findChild(sheet, "settingsImportLater").visible)
            sheet.close()

            // Only settings of a newer version: they can still be taken along.
            Preferences.settingsFileReport = JSON.stringify({ ok: true, error: "", applied: 0, changed: 0,
                skipped: [], later: ["somethingNew"], excluded: 0 })
            page.askToImport("file:///C:/Users/me/newer.json")
            verify(findChild(sheet, "settingsImportConfirm").visible)
            sheet.close()

            // What opens something sensitive is named as its row is, once, and left to the user.
            Preferences.settingsFileReport = JSON.stringify({ ok: true, error: "", applied: 2, changed: 1, skipped: [], excluded: 0,
                byHand: ["clipboardExcludedApps", "clipboardHistoryExcludedApps", "syncPasswords"] })
            page.askToImport("file:///C:/Users/me/open.json")
            const byHand = findChild(sheet, "settingsImportByHand")
            verify(byHand.visible)
            compare(byHand.text, "Left out, change yourself if you want: Apps kept out of clipboard history, Sync copied passwords")
            verify(findChild(sheet, "settingsImportConfirm").visible)
            sheet.close()

            // Nothing to change: nothing to import.
            Preferences.settingsFileReport = JSON.stringify({ ok: true, error: "", applied: 5, changed: 0, skipped: [], excluded: 0 })
            page.askToImport("file:///C:/Users/me/same.json")
            compare(findChild(sheet, "settingsImportDetail").text, "Your settings already match this file.")
            verify(!byHand.visible)
            verify(!findChild(sheet, "settingsImportConfirm").visible)
            sheet.close()
            compare(Preferences.settingsImports.length, 1)
            Preferences.settingsFileReport = '{"ok":true,"error":"","applied":3,"changed":2,"skipped":[],"excluded":0}'
        }

        // A slow folder answers later: only the file picked last is asked about.
        function test_a_settings_file_that_answers_late_doesnt_replace_a_newer_pick() {
            const page = make()
            page.showSection("general")
            Preferences.settingsFileAnswers = false
            page.askToImport("file:///S:/slow.json")
            page.askToImport("file:///C:/Users/me/second.json")
            const sheet = () => onDemandParts(page).map((p) => p.item).find((it) => it && it.objectName === "settingsImportSheet")
            verify(!sheet() || !sheet().opened, "nothing shows until the file is read")
            Preferences.settingsFileChecked("file:///S:/slow.json", Preferences.settingsFileReport)
            verify(!sheet() || !sheet().opened, "another file was picked since")
            Preferences.settingsFileChecked("file:///C:/Users/me/second.json", Preferences.settingsFileReport)
            verify(sheet() && sheet().opened)
            compare(sheet().url, "file:///C:/Users/me/second.json")
            sheet().close()
            Preferences.settingsFileAnswers = true
        }

        function test_importing_says_what_shorter_retention_deletes() {
            const page = make()
            page.showSection("general")
            Preferences.settingsFileReport = JSON.stringify({ ok: true, error: "", applied: 3, changed: 3, skipped: [],
                excluded: 0, shortened: [{ key: "notificationHistoryDays", days: 3 },
                    { key: "timelineRetentionDays", days: 365 }, { key: "chatRetentionDays", days: 7 }] })
            page.askToImport("file:///C:/Users/me/short.json")
            const sheet = onDemandParts(page).map((p) => p.item).find((it) => it && it.objectName === "settingsImportSheet")
            const deletes = findChild(sheet, "settingsImportDeletes")
            verify(deletes.visible, "it says what goes before importing")
            compare(deletes.text, "Notification history older than 3 days is deleted now.\n"
                + "Timeline entries on this PC older than a year are deleted now.\n"
                + "Chat notes on this PC older than a week are deleted now. Files stay, and your other devices keep their copies.")
            verify(findChild(sheet, "settingsImportConfirm").visible)
            sheet.close()

            // Each choice has its own words.
            compare(page.importDeletes([{ key: "chatRetentionDays", days: 1 }, { key: "chatRetentionDays", days: 30 },
                { key: "timelineRetentionDays", days: 30 }, { key: "timelineRetentionDays", days: 90 },
                { key: "notificationHistoryDays", days: 1 }, { key: "notificationHistoryDays", days: 7 },
                { key: "notificationHistoryDays", days: 30 }]), [
                "Chat notes on this PC older than a day are deleted now. Files stay, and your other devices keep their copies.",
                "Chat notes on this PC older than 30 days are deleted now. Files stay, and your other devices keep their copies.",
                "Timeline entries on this PC older than 30 days are deleted now.",
                "Timeline entries on this PC older than 90 days are deleted now.",
                "Notification history older than a day is deleted now.",
                "Notification history older than a week is deleted now.",
                "Notification history older than 30 days is deleted now."
            ])
            compare(page.importDeletes([{ key: "somethingElse", days: 1 }]), [])
            compare(page.importDeletes(undefined), [])

            // A file that changes nothing deletes nothing.
            Preferences.settingsFileReport = JSON.stringify({ ok: true, error: "", applied: 3, changed: 0, skipped: [],
                excluded: 0, shortened: [{ key: "chatRetentionDays", days: 7 }] })
            page.askToImport("file:///C:/Users/me/same.json")
            verify(!findChild(sheet, "settingsImportDeletes").visible)
            sheet.close()
            Preferences.settingsFileReport = '{"ok":true,"error":"","applied":3,"changed":2,"skipped":[],"excluded":0}'
        }

        // Timed incognito from the Shelf (#1611): the switch says when it
        // ends, new limits keep that end, and turning it off drops it.
        function test_timed_incognito_shows_its_time_left_in_settings() {
            ClipboardOverlays.startIncognito(15)
            const page = make()
            page.showSection("clipboard")
            const toggle = findChild(page, "clipboardIncognito")
            verify(toggle.checked)
            verify(firstIn(page, (it) => it.text === "Ends in 15 min. Clips still sync."), "the time left shows")
            ClipboardOverlays.clipsToDelete = 0
            pickClipLimit(page, "clipboardRetention", "0")
            verify(JSON.parse(ClipboardOverlays.clipboardHistoryPolicy).until > 0, "new limits keep the end")
            toggle.toggled(false)
            compare(JSON.parse(ClipboardOverlays.clipboardHistoryPolicy).until, 0)
            verify(firstIn(page, (it) => it.text === "Pause saving new clips to history on this PC. Clips still sync."))
            ClipboardOverlays.applyClipboardHistoryPolicy(false, 50, 604800)
        }

        // #1293: "Move a copied item to the top" toggles Preferences.clipboardMoveToTop
        // and waits for clipboard history to be on.
        function test_clipboard_move_to_top_toggle_updates_preference() {
            const wasHistory = Preferences.clipboardHistory
            const wasMove = Preferences.clipboardMoveToTop
            try {
                Preferences.clipboardHistory = true
                Preferences.clipboardMoveToTop = true
                const page = make()
                page.showSection("clipboard")
                const toggle = findChild(page, "clipboardMoveToTop")
                verify(toggle, "clipboardMoveToTop toggle is in Clipboard")
                verify(toggle.enabled)
                verify(toggle.checked)
                toggle.toggled(false)
                verify(!Preferences.clipboardMoveToTop)
                verify(!toggle.checked)

                Preferences.clipboardHistory = false
                verify(!toggle.enabled, "disabled when clipboard history is off")
            } finally {
                Preferences.clipboardHistory = wasHistory
                Preferences.clipboardMoveToTop = wasMove
            }
        }

        // Clearing clipboard history in Storage keeps pinned clips (#1303).
        function test_clearing_clipboard_history_keeps_pinned_clips() {
            Diagnostics.dataRetentionSummary = JSON.stringify({ clipboardItems: 3 })
            ClipboardOverlays.shelfCalls = []
            const page = make()
            page.showSection("storage")
            const row = firstIn(page, (it) => it.title === "Clipboard history" && it.iconPath !== undefined
                                && it.description !== undefined)
            verify(row, "Storage has the clipboard history row")
            const clear = firstIn(row, (it) => it.text === "Clear" && typeof it.clicked === "function")
            verify(clear, "the clipboard history row has Clear")
            verify(clear.visible)
            clear.clicked()
            const asking = onDemandParts(page).filter((p) => p.item !== null && p.item.opened)
            compare(asking.length, 1, "it asks first")
            const sheet = asking[0].item
            compare(sheet.title, "Clear clipboard history?")
            verify(sheet.detail.indexOf("Pinned clips") >= 0, "it says pinned clips stay")
            firstIn(sheet, (it) => it.text === "Clear" && typeof it.clicked === "function").clicked()
            compare(ClipboardOverlays.shelfCalls.map(call => call.name), ["clearUnpinned"])
            Diagnostics.dataRetentionSummary = "{}"
            ClipboardOverlays.shelfCalls = []
        }

        function test_a_chat_notes_period_that_deletes_nothing_applies_at_once() {
            Preferences.chatRetentionDays = 7
            Preferences.chatNotesToDelete = 0
            const page = make()
            // Longer: nothing older is left, so no question.
            compare(pickChatRetention(page, "30"), null)
            compare(Preferences.chatRetentionDays, 30)
            // Off deletes nothing and doesn't count.
            Preferences.chatNotesAskedDays = -1
            compare(pickChatRetention(page, "0"), null)
            compare(Preferences.chatRetentionDays, 0)
            compare(Preferences.chatNotesAskedDays, -1)
        }

        // Hive Dark offers Pure black on its own (Hive has no Mica); Wax doesn't.
        function test_hive_dark_shows_the_pure_black_switch() {
            Preferences.theme = "hive"
            Preferences.colorMode = "dark"
            const page = make()
            page.showSection("appearance")
            const pureBlack = () => rowsOf(page, "appearance").find((r) => r.title === "Pure black (AMOLED)")
            tryVerify(() => pureBlack() !== undefined && pureBlack().item.visible, 3000,
                      "Pure black shows for Hive Dark")
            verify(!rowsOf(page, "appearance").some((r) => r.title === "Mica backdrop" && r.item.visible),
                   "without the Mica row")
            Preferences.colorMode = "light"
            tryVerify(() => !pureBlack().item.visible, 3000, "and not for Wax")
        }

        // Shelf auto-close delay (#1344) and clip device label (#1280) live under Clipboard › Shelf.
        function test_shelf_delay_and_device_label_settings() {
            Preferences.shelfControls = "{}"
            const page = make()
            page.showSection("clipboard")
            const delay = findChild(page, "shelfAutoCloseDelay")
            verify(delay, "auto-close delay choice is in Clipboard")
            compare(delay.value, "0")
            compare(delay.options.map((o) => o.value), ["0", "5", "15", "30", "60", "300", "900"])
            compare(delay.options.map((o) => o.label), [
                "Immediately", "5 seconds", "15 seconds", "30 seconds", "1 minute", "5 minutes", "15 minutes"
            ])
            delay.picked("30")
            compare(JSON.parse(Preferences.shelfControls).autoCloseSeconds, 30)
            compare(delay.value, "30")

            const showDevice = findChild(page, "shelfShowClipDevice")
            verify(showDevice, "clip device label switch is in Clipboard")
            verify(showDevice.checked, "on by default")
            showDevice.toggled(false)
            compare(JSON.parse(Preferences.shelfControls).showClipDevice, false)
            verify(!showDevice.checked)
            compare(JSON.parse(Preferences.shelfControls).autoCloseSeconds, 30, "keeps sibling options")
        }

        // #313: one switch, one line saying where the link stands, and the button that fixes it.
        function test_the_bluetooth_link_says_where_it_stands() {
            if (Qt.platform.os === "osx")
                skip("the Mac has no Bluetooth link yet")
            const page = make()
            waitForSections(page)
            const row = findChild(page, "bluetoothLinkRow")
            const fix = findChild(page, "bluetoothLinkFix")
            verify(row && fix)
            // The section may be off screen: the button shows while the row can fix something.
            Preferences.bluetoothLink = false
            Diagnostics.bluetoothLinkStatus = "waiting"
            compare(row.reason, "", "off says nothing more")
            verify(!row.canFix)

            Preferences.bluetoothLink = true
            Diagnostics.bluetoothLinkStatus = "not_paired"
            verify(row.canFix)
            compare(fix.text, "Pair over Bluetooth")
            verify(!row.reasonMuted, "what's missing reads as a warning")
            const pairs = Diagnostics.pairOverBluetoothCalls
            fix.clicked()
            compare(Diagnostics.pairOverBluetoothCalls, pairs + 1)

            Diagnostics.bluetoothLinkStatus = "bt_off"
            compare(fix.text, "Turn on Bluetooth")
            const turns = Diagnostics.turnOnBluetoothLinkCalls
            fix.clicked()
            compare(Diagnostics.turnOnBluetoothLinkCalls, turns + 1)

            Diagnostics.bluetoothLinkStatus = "waiting"
            compare(row.reason, "Waiting for the phone")
            verify(row.reasonMuted)
            verify(!row.canFix)
            Diagnostics.bluetoothLinkStatus = "connected"
            compare(row.reason, "Connected over Bluetooth")
            verify(!row.canFix)

            Preferences.bluetoothLink = false
            Diagnostics.bluetoothLinkStatus = ""
        }

        // #1905: a phone that's only reached over Bluetooth, on its own card.
        function test_bluetooth_only_says_why_it_cant_and_can_always_be_ended() {
            if (Qt.platform.os === "osx")
                skip("the Mac has no Bluetooth link yet")
            addPhone()
            const page = make()
            waitForSections(page)
            const phone = DeviceList.get(0).deviceId
            const name = DeviceList.get(0).name
            const row = findChild(page, "bluetoothOnly:" + phone)
            verify(row, "the phone's card has it")
            const toggle = findChild(row, "bluetoothOnlyToggle")
            const stands = (now) => Diagnostics.bluetoothOnlyPhones = JSON.stringify({ [phone]: now })
            const off = { on: false, there: false, possible: false }

            Preferences.bluetoothLink = false
            Diagnostics.bluetoothLinkStatus = "off"
            stands(off)
            verify(!toggle.checked && !toggle.enabled)
            compare(row.reason, "Turn on \"Bluetooth when there's no network\" first, under Connection.")
            verify(!row.reasonMuted)

            Preferences.bluetoothLink = true
            Diagnostics.bluetoothLinkStatus = "no_adapter"
            compare(row.reason, "This PC has no Bluetooth")
            Diagnostics.bluetoothLinkStatus = "ready"
            compare(row.reason, "Turn on \"Bluetooth when there's no network\" on " + name + " first. It needs NectarLink 0.1.9.")
            verify(!toggle.enabled)

            stands({ on: false, there: false, possible: true })
            compare(row.reason, "")
            verify(toggle.enabled && !toggle.checked)
            toggle.toggled(true)
            compare(Diagnostics.bluetoothOnlyCalls[Diagnostics.bluetoothOnlyCalls.length - 1], { device: phone, on: true })

            // On, with this PC's Bluetooth gone: it can still be turned off.
            stands({ on: true, there: false, possible: false })
            Diagnostics.bluetoothLinkStatus = "bt_off"
            compare(row.reason, "Bluetooth is off on this PC")
            verify(toggle.enabled && toggle.checked)
            toggle.toggled(false)
            compare(Diagnostics.bluetoothOnlyCalls[Diagnostics.bluetoothOnlyCalls.length - 1], { device: phone, on: false })

            // Turned off here while the phone couldn't hear of it.
            stands({ on: false, there: true, possible: true })
            Diagnostics.bluetoothLinkStatus = "waiting"
            compare(row.reason, "It's on for this PC on " + name + ". Turn it off there, or bring it near to connect over Bluetooth.")

            Diagnostics.bluetoothOnlyPhones = "{}"
            Diagnostics.bluetoothOnlyCalls = []
            Diagnostics.bluetoothLinkStatus = ""
            Preferences.bluetoothLink = false
        }

        // The link itself can't be turned off under a phone that has nothing else.
        function test_the_bluetooth_link_stays_on_for_a_phone_that_needs_it() {
            if (Qt.platform.os === "osx")
                skip("the Mac has no Bluetooth link yet")
            addPhone()
            const page = make()
            waitForSections(page)
            const toggle = findChild(page, "bluetoothLinkToggle")
            const row = findChild(page, "bluetoothLinkRow")
            Preferences.bluetoothLink = false
            verify(toggle.enabled && !toggle.checked)
            Diagnostics.bluetoothOnlyPhones = JSON.stringify({ [DeviceList.get(0).deviceId]: { on: true, there: false, possible: true } })
            verify(toggle.checked && !toggle.enabled)
            compare(row.description, "Stays on for " + DeviceList.get(0).name + ", set to Bluetooth only under Devices.")
            Diagnostics.bluetoothOnlyPhones = "{}"
            verify(toggle.enabled && !toggle.checked)
        }

        function test_links_open_their_section_and_row() {
            const page = make()
            page.openTarget("settings:general:island")
            compare(page.currentSection, "general")
            compare(page.pendingRow, page.findRow("general", "island"))
            // Links from before #813 open where those settings live now.
            page.openTarget("settings:support")
            compare(page.currentSection, "help")
            page.openTarget("settings:files_sync:folder_sync")
            compare(page.currentSection, "files")
            compare(page.pendingRow, page.findRow("files", "folder_sync"))
            page.openTarget("settings:camera_audio")
            compare(page.currentSection, "camera")
            // Not a settings link.
            page.openTarget("home:device")
            compare(page.currentSection, "camera")
        }

        function test_disconnect_alerts_toggle_is_in_notifications_and_off_by_default() {
            const page = make()
            page.showSection("notifications")
            tryVerify(() => page.sectionItem("notifications").loaded)
            const toggle = findChild(page, "disconnectAlertsToggle")
            verify(toggle, "Disconnect alerts switch is in Notifications")
            verify(!toggle.checked, "off by default")
            toggle.toggled(true)
            verify(Preferences.disconnectAlerts)
            verify(toggle.checked)
            toggle.toggled(false)
            verify(!Preferences.disconnectAlerts)
        }

        function test_pop_ups_that_stay_are_for_the_apps_picked() {
            NotificationList.apps = JSON.stringify([
                { app: "com.bank", name: "Bank", icon: "", rule: "show", onPc: false, ownPopups: false },
                { app: "com.game", name: "Game", icon: "", rule: "hidden", onPc: false, ownPopups: false }
            ])
            const page = make()
            page.showSection("notifications")
            tryVerify(() => page.sectionItem("notifications").loaded)
            const time = findChild(page, "ownPopupTime")
            verify(!time.visible, "no app picked: nothing to set")
            findChild(page, "chooseOwnPopupApps").clicked()
            tryVerify(() => findChild(page, "ownPopup:com.bank") !== null)
            verify(findChild(page, "ownPopup:com.game") === null, "it never pops up")
            NotificationList.setOwnPopupsCalls = []
            findChild(page, "ownPopup:com.bank").toggled(true)
            compare(NotificationList.setOwnPopupsCalls, [{ app: "com.bank", on: true }])
            NotificationList.apps = JSON.stringify([
                { app: "com.bank", name: "Bank", icon: "", rule: "show", onPc: false, ownPopups: true }])
            tryVerify(() => time.visible)
            const seconds = findChild(page, "ownPopupSeconds")
            compare(seconds.value, "0", "until closed")
            seconds.picked("60")
            compare(Preferences.ownPopupSeconds, 60)
            Preferences.ownPopupSeconds = 0
            NotificationList.apps = "[]"
        }

        function test_pop_ups_that_stay_say_why_a_system_cant_have_them() {
            for (const why of ["layer", "mac"]) {
                OwnPopups.whyNot = why
                const page = make()
                page.showSection("notifications")
                tryVerify(() => page.sectionItem("notifications").loaded)
                verify(findChild(page, "own-popups").reason.length > 0, why)
                verify(!findChild(page, "chooseOwnPopupApps").visible, why)
            }
            OwnPopups.whyNot = ""
        }

        function test_adb_commands_are_off_until_turned_on() {
            AdbCommands.reset()
            Preferences.usbDebugging = true
            const page = make()
            page.showSection("connection")
            tryVerify(() => page.sectionItem("connection").loaded)
            const toggle = findChild(page, "adbCommandsToggle")
            const row = findChild(page, "adbCommandsRow")
            verify(toggle && row)
            verify(!toggle.checked)
            verify(!findChild(page, "adbCommandsOpen").visible)
            toggle.toggled(true)
            verify(AdbCommands.enabled)
            verify(toggle.checked)
            compare(row.reason, "")
            Preferences.usbDebugging = false
            verify(row.reason.length > 0, "it needs adb")
            toggle.toggled(false)
            verify(!AdbCommands.enabled)
            AdbCommands.reset()
        }

        function test_local_api_port_input_is_accessible() {
            const page = make()
            page.showSection("connection")
            tryVerify(() => page.sectionItem("connection").loaded)
            const portEdit = findChild(page, "localApiPortEdit")
            verify(portEdit !== null)
            compare(portEdit.Accessible.name, "Local automation API port")
        }

        function test_local_api_says_whether_it_runs() {
            const page = make()
            page.showSection("connection")
            tryVerify(() => page.sectionItem("connection").loaded)
            const row = findChild(page, "localApiRow")
            verify(row !== null)
            verify(row.description.indexOf("asks you before") > 0)
            Preferences.localApiEnabled = true
            for (const state of ["starting", "taken", "failed", "listening"]) {
                Preferences.localApiState = state
                compare(row.description.indexOf("Listening") >= 0, state === "listening", state)
                compare(row.reason.length > 0, state === "taken" || state === "failed", state)
            }
            Preferences.localApiState = "off"
            Preferences.localApiEnabled = false
        }

        function test_beside_options_persist_per_device_and_preview() {
            AppController.sendsMouseForTest = true
            addPhone()
            Preferences.besideOptions = JSON.stringify({ "phone-1": { zonePosition: "middle" } })
            const page = make()
            page.showSection("control")
            tryVerify(() => page.sectionItem("control").loaded)
            const where = findChild(page, "besideWhere")
            compare(where.text, "Off")
            const zoneHeight = findChild(page, "besideZoneHeight")
            verify(zoneHeight, "Zone height picker is in Control")
            verify(!zoneHeight.parent.visible, "nothing to set until it has a place")
            Preferences.besidePlaces = JSON.stringify([{ device: "phone-1", side: "right", monitor: "m2" }])
            compare(where.text, "Right")
            verify(zoneHeight.parent.visible, "zone height shows for top/middle/bottom")
            compare(zoneHeight.value, "50")

            // Where it is, and where it crosses, is on the page with the monitors.
            findChild(page, "besideArrange").clicked()
            const sheet = onDemandParts(page).map((part) => part.item).find((item) => item && item.layoutJson !== undefined)
            verify(sheet && sheet.opened)
            compare(sheet.selected, "phone-1")
            sheet.closeNow()

            const beforeHeight = Preferences.besidePreviewCalls
            zoneHeight.picked("25")
            compare(JSON.parse(Preferences.besideOptions)["phone-1"].zoneHeight, 25)
            compare(zoneHeight.value, "25")
            compare(Preferences.besidePreviewCalls, beforeHeight + 1)

            const dwell = findChild(page, "besideDwellSlider")
            verify(dwell, "Edge delay slider is in Control")
            compare(dwell.value, 200, "defaults to 0.2 s")
            compare(dwell.valueText, "0.2 s")
            const dwellText = findChild(page, "besideDwellText")
            verify(dwellText && dwellText.visible, "it's to be seen beside the slider")
            compare(dwellText.text, "0.2 s")
            const dwellWidth = dwellText.width
            dwell.moved(0)
            compare(JSON.parse(Preferences.besideOptions)["phone-1"].dwellMs, 0)
            compare(dwell.valueText, "Instant")
            compare(dwellText.text, "Instant")
            verify(!dwellText.truncated)
            compare(dwellText.width, dwellWidth, "the slider stays put")
            dwell.moved(2000)
            compare(JSON.parse(Preferences.besideOptions)["phone-1"].dwellMs, 2000)
            compare(dwell.valueText, "2.0 s")
            compare(dwellText.text, "2.0 s")
            compare(JSON.parse(Preferences.besideOptions)["phone-1"].zonePosition, "middle", "keeps zone options")

            const dragToggle = findChild(page, "besideDragToScrollToggle")
            verify(dragToggle, "Drag to scroll switch is on the phone card")
            verify(!dragToggle.checked, "off by default")
            dragToggle.toggled(true)
            compare(JSON.parse(Preferences.besideOptions)["phone-1"].dragToScroll, true)
            verify(dragToggle.checked)
            compare(JSON.parse(Preferences.besideOptions)["phone-1"].dwellMs, 2000, "keeps sibling options")
        }

        // Which key is which, for a Mac only (Discussion #432).
        function test_a_mac_beside_the_pc_has_its_keys() {
            AppController.sendsMouseForTest = true
            addPhone({ deviceId: "mac-1", name: "MacBook", rawName: "MacBook", kind: "laptop", os: "macos" })
            addPhone({ deviceId: "pc-1", name: "Office PC", rawName: "Office PC", kind: "desktop", os: "windows" })
            Preferences.besidePlaces = JSON.stringify([{ device: "mac-1", side: "right", monitor: "" }])
            Preferences.besideOptions = "{}"
            const page = make()
            page.showSection("control")
            tryVerify(() => page.sectionItem("control").loaded)
            const row = page.findRow("control", "besideMacKeysRow")
            verify(row !== null)
            tryVerify(() => row.visible)
            const keys = findChild(row, "besideMacKeys")
            compare(keys.options.map((o) => o.value), ["windows", "mac", "own"])
            compare(keys.value, "windows", "as it always was")
            // Its own card's: the other PC has them too, out of sight.
            const card = row.parent
            const alt = findChild(card, "beside:macAlt")
            verify(alt !== null)
            let altRow = alt
            while (altRow.title !== "Alt")
                altRow = altRow.parent
            verify(!altRow.visible)

            keys.picked("mac")
            compare(keys.value, "mac")
            verify(!altRow.visible, "each key only with Your own")
            keys.picked("own")
            tryVerify(() => altRow.visible)
            compare(["macCtrl", "macWin", "macAlt"].map((k) => findChild(card, "beside:" + k).value),
                ["command", "control", "option"])
            alt.picked("command")
            const saved = JSON.parse(Preferences.besideOptions)["mac-1"]
            compare([saved.macKeys, saved.macAlt], ["own", "command"])
            compare(alt.value, "command")

            // Beside another PC there's nothing to pick.
            Preferences.besidePlaces = JSON.stringify([{ device: "pc-1", side: "right", monitor: "" }])
            tryVerify(() => !row.visible)
            Preferences.besideOptions = "{}"
        }

        // And a Mac's on a PC (#1807), never on another Mac or a phone.
        function test_a_pc_beside_a_mac_has_its_keys() {
            AppController.sendsMouseForTest = true
            addPhone({ deviceId: "pc-1", name: "Office PC", rawName: "Office PC", kind: "desktop", os: "windows" })
            Preferences.besidePlaces = JSON.stringify([{ device: "pc-1", side: "right", monitor: "" }])
            Preferences.besideOptions = "{}"
            const page = make()
            page.showSection("control")
            tryVerify(() => page.sectionItem("control").loaded)
            const row = findChild(page, "besidePcKeysRow")
            verify(row !== null)
            compare(row.fromAMac, Qt.platform.os === "osx")
            row.fromAMac = true
            tryVerify(() => row.visible)
            const keys = findChild(row, "besidePcKeys")
            compare(keys.value, "mac", "as it always was")
            const before = row.description
            keys.picked("pc")
            compare(JSON.parse(Preferences.besideOptions)["pc-1"].pcKeys, "pc")
            compare(keys.value, "pc")
            verify(row.description !== before)
            row.fromAMac = false
            verify(!row.visible)
            Preferences.besideOptions = "{}"
            Preferences.besidePlaces = "[]"
        }

        // Ctrl+Alt+Esc has other names on a Mac's keyboard, and Command isn't one of them.
        function test_a_mac_names_its_own_keys_to_bring_the_mouse_back() {
            AppController.sendsMouseForTest = true
            for (const other of [{}, { deviceId: "pc-1", name: "Office PC", rawName: "Office PC", kind: "desktop", os: "windows" }]) {
                DeviceList.clear()
                addPhone(other)
                const page = make()
                page.showSection("control")
                tryVerify(() => page.sectionItem("control").loaded)
                const row = findChild(page, "besideThisPcRow")
                compare(row.macKeys, Qt.platform.os === "osx")
                row.macKeys = true
                verify(row.description.indexOf("press Control+Option+Esc,") > 0, row.description)
                verify(row.description.indexOf("Ctrl") < 0, row.description)
                row.macKeys = false
                verify(row.description.indexOf("press Ctrl+Alt+Esc,") > 0, row.description)
            }
        }

        function test_a_device_above_the_pc_has_a_zone_from_left_to_right() {
            AppController.sendsMouseForTest = true
            addPhone()
            const at = (side) => Preferences.besidePlaces = JSON.stringify([{ device: "phone-1", side: side, monitor: "" }])
            at("left")
            Preferences.besideOptions = JSON.stringify({ "phone-1": { zonePosition: "top", zoneHeight: 25, dwellMs: 200 } })
            const page = make()
            page.showSection("control")
            tryVerify(() => page.sectionItem("control").loaded)
            const row = findChild(page, "besideThisPcRow")
            const length = findChild(page, "besideZoneLengthRow")
            compare(length.title, "Zone height")
            const usual = row.description
            at("top")
            compare(findChild(page, "besideWhere").text, "Top")
            compare(length.title, "Zone width")
            compare(row.description, usual)

            // A phone from before it: said where it's picked, and gone with an update.
            AppController.oldPointerPeers = ({ "phone-1": true })
            AppController.capsRevision += 1
            verify(row.description.indexOf("Update NectarLink") >= 0, row.description)
            at("right")
            compare(row.description, usual, "its sides work")
            AppController.oldPointerPeers = ({})
            AppController.capsRevision += 1
        }

        function test_beside_pc_peer_follows_mirror_pointer_capability() {
            AppController.sendsMouseForTest = true
            DeviceList.append({
                deviceId: "mac-1", name: "MacBook Pro", rawName: "MacBook Pro", hasNickname: false,
                kind: "laptop", os: "macos", osVersion: "15.0", model: "", online: true,
                path: "lan", rttMs: 5, battery: 90, charging: false, batteryPlugged: "",
                batteryFullIn: -1, cellBars: -1, cellType: "", wifiBars: 3, power: "n/a",
                lastSeen: 0, pairedAt: 0, accent: "", screen: "", reconnect: true,
                proximity: "", proximityReason: "", removedByPeer: false, notifyHeldAway: false, awayNotify: true,
                awayControl: true, proximityLevel: "room", proximityRssi: -999
            })
            DeviceList.revision += 1
            AppController.pointerPeers = ({ "mac-1": false })
            AppController.capsRevision += 1

            const page = make()
            page.showSection("control")
            tryVerify(() => page.sectionItem("control").loaded)
            const besideRow = findChild(page, "besideThisPcRow")
            verify(besideRow !== null)
            verify(!besideRow.visible, "older Mac without mirror.pointer stays hidden")

            AppController.pointerPeers = ({ "mac-1": true })
            AppController.capsRevision += 1
            verify(besideRow.visible, "Mac offering mirror.pointer shows Beside this PC")
        }

        function test_sidebar_pages_row_reorders_and_resets_order() {
            const page = make()
            page.showSection("appearance")
            tryVerify(() => page.sectionItem("appearance").loaded)
            const reorderBtn = findChild(page, "reorderRailPagesBtn")
            const resetBtn = findChild(page, "resetRailPagesBtn")
            verify(reorderBtn !== null && resetBtn !== null)
            verify(!resetBtn.enabled, "Reset order disabled when default")

            reorderBtn.clicked()
            const sheetLoader = findChild(page, "railPagesSheet")
            verify(sheetLoader && sheetLoader.item && sheetLoader.item.opened)
            sheetLoader.item.close()

            Preferences.moveRailPage("photos", 0)
            verify(resetBtn.enabled, "Reset order enabled after custom order")
            resetBtn.clicked()
            verify(!Preferences.railPagesCustom)
            verify(!resetBtn.enabled)
        }
    }
}
