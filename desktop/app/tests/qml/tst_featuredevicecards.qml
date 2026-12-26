// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A feature's device cards in Settings (#293): a switch the phone hasn't
// allowed is greyed with its reason and Ask on phone, the ask goes to the
// phone, and an older phone, a disconnected one and a pair that can't do
// it each say so instead. All of it from the capability matrix.
Item {
    id: root
    width: 640
    height: 1600

    SettingsLogic {
        id: logic
    }

    readonly property var rows: [
        { toggle: "storage", feature: ["files.storage", "files.browse_phone"], title: "Show the phone in File Explorer",
          kinds: ["phone", "tablet"] },
        { toggle: "files", feature: "files.send", pcFeature: "pc.files", title: "Files", kinds: ["phone", "tablet", "pc"] },
        // One switch, worded for each kind of device (#731).
        { toggle: "links", feature: "device.links_to_pc", title: "Open links from this phone", kinds: ["phone", "tablet"] },
        { toggle: "links", title: "Open links from this PC", kinds: ["pc"] }
    ]

    FeatureDeviceCards {
        id: cards
        width: 600
        logic: logic
        rows: root.rows
    }

    // Talk through this PC: call sound or an app's voice chat, either one.
    readonly property var callRows: [
        { toggle: "call_audio", feature: ["calls.audio", "calls.audio_app"], anyFeature: true,
          title: "Talk through this PC", kinds: ["phone", "tablet"] }
    ]

    FeatureDeviceCards {
        id: callCards
        y: 950
        width: 600
        logic: logic
        rows: root.callRows
    }

    // Sharing this PC's screen: a phone's switch, and another PC's only while
    // it's on. The extra is the phone's.
    FeatureDeviceCards {
        id: screenCards
        y: 1200
        width: 600
        logic: logic
        rows: [
            { toggle: "pc_mirror", title: "Share PC screen to phone", kinds: ["phone", "tablet"] },
            { toggle: "pc_mirror", title: "See this PC's screen", kinds: ["pc"], whileOn: true }
        ]
        extraKinds: ["phone", "tablet"]
        extra: Component { Item { objectName: "phoneExtra"; height: 10 } }
    }

    // Only the Uses line under the cards (Calls: Phone and Contacts).
    FeatureDeviceCards {
        id: usesCards
        y: 600
        // Wide enough for the sentence and the link on one row even with the
        // test runner's 11 px placeholder glyphs.
        width: 900
        logic: logic
        uses: ["phone", "contacts"]
    }

    // The Clipboard section's footer: two settings that live elsewhere.
    RelatedLink {
        id: twoLinks
        y: 760
        width: 600
        text: "Clipboard history is in"
        linkText: "Storage and privacy"
        moreText: "Copy received files is in"
        moreLinkText: "Files"
        property string opened: ""
        onActivated: opened = "storage"
        onMoreActivated: opened = "files"
    }

    TestCase {
        name: "FeatureDeviceCards"
        when: windowShown

        function init() {
            DeviceList.clear()
            AppController.holdDeviceToggles = false
            AppController.heldDeviceToggles = []
            AppController.asks = []
            logic.asked = ({})
            AppController.deviceTogglesFor = { p1: [{ name: "storage", on: false }, { name: "files", on: true }] }
            AppController.peerPermissionsFor = { p1: { power: "assist", permissions: [], allows: [], canAsk: true } }
            AppController.featureStates = {
                "p1:files.storage": { state: "locked", action: "allowOnPhone", target: "storage" },
                "p1:files.send": { state: "available" }
            }
            DeviceList.append({ deviceId: "p1", name: "Pixel 9", kind: "phone", os: "android", online: true,
                                 proximity: "", awayControl: false })
            tryVerify(() => logic.devices.length === 1)
            AppController.capsRevision++
            waitForRendering(cards, 500)
        }

        function cleanup() {
            DeviceList.clear()
            tryVerify(() => logic.devices.length === 0)
        }

        function storageRow() { return findChild(cards, "row:storage") }
        function storageToggle() { return findChild(cards, "toggle:storage") }
        function storageAsk() { return findChild(cards, "ask:storage") }

        function test_a_switch_the_phone_hasnt_allowed_is_greyed_with_its_reason() {
            const row = storageRow()
            verify(row)
            compare(row.reason, "Waiting for Pixel 9 to allow this")
            verify(row.dimmed)
            verify(!row.reasonMuted)
            verify(!storageToggle().enabled)
            compare(storageToggle().Accessible.description, "Waiting for Pixel 9 to allow this")
            fuzzyCompare(storageToggle().opacity, 0.38, 0.01)
            verify(storageAsk().visible)
            compare(storageAsk().text, "Allow this on Pixel 9")
            // An allowed one is untouched.
            const files = findChild(cards, "row:files")
            compare(files.reason, "")
            verify(!files.dimmed)
        }

        function test_asking_sends_and_says_where_to_finish() {
            mouseClick(storageAsk())
            compare(AppController.asks, ["p1|allow:storage"])
            tryCompare(storageRow(), "reason", "Sent. Finish on Pixel 9.")
            tryVerify(() => !storageAsk())
        }

        function test_an_older_phone_gets_words_instead_of_a_button() {
            AppController.peerPermissionsFor = { p1: { power: "assist", permissions: [], allows: null, canAsk: false } }
            AppController.capsRevision++
            tryCompare(storageRow(), "reason", "Waiting for Pixel 9 to allow this · Open NectarLink on Pixel 9 to allow it.")
            tryVerify(() => !storageAsk())
        }

        function test_a_phone_that_isnt_connected_has_no_ask_button() {
            DeviceList.setProperty(0, "online", false)
            tryVerify(() => logic.devices.length === 1 && !logic.devices[0].online)
            waitForRendering(cards, 500)
            tryVerify(() => !storageAsk())
            compare(storageRow().reason, "Waiting for Pixel 9 to allow this")
        }

        function test_a_pair_that_cant_do_it_has_no_dead_switch() {
            AppController.featureStates = {
                "p1:files.storage": { state: "unsupported", reason: "android:11" },
                "p1:files.send": { state: "available" }
            }
            AppController.capsRevision++
            tryCompare(storageRow(), "reason", "Not on Pixel 9: needs Android 11")
            verify(storageRow().reasonMuted)
            verify(!storageToggle().visible)
        }

        function test_a_harmony_phone_says_why() {
            AppController.featureStates = {
                "p1:files.storage": { state: "unsupported", reason: "harmonyos" },
                "p1:files.send": { state: "available" }
            }
            AppController.capsRevision++
            tryCompare(storageRow(), "reason", "Not on Pixel 9: HarmonyOS doesn't allow it")
            verify(!storageToggle().visible)
        }

        function test_a_blocked_switch_that_is_on_still_turns_off() {
            AppController.setDeviceToggle("p1", "storage", true)
            tryCompare(storageToggle(), "enabled", true)
            fuzzyCompare(storageToggle().opacity, 0.38, 0.01, "on, but not working")
            mouseClick(storageToggle())
            compare(AppController.deviceToggles("p1")[0].on, false)
        }

        // Allowed, so its switch works: storage, off.
        function allowStorage() {
            AppController.featureStates = {
                "p1:files.storage": { state: "available" },
                "p1:files.send": { state: "available" }
            }
            AppController.capsRevision++
            tryCompare(storageToggle(), "enabled", true)
        }

        function test_flipping_a_switch_keeps_every_row_and_the_focus() {
            allowStorage()
            const toggle = storageToggle()
            const row = storageRow()
            const files = findChild(cards, "toggle:files")
            toggle.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Space)
            compare(AppController.deviceToggles("p1")[0].on, true)
            // The write bumps the revision, then the capability matrix moves.
            AppController.capsRevision++
            waitForRendering(cards, 500)
            compare(storageToggle(), toggle, "the same switch, not a new one in its place")
            compare(storageRow(), row)
            compare(findChild(cards, "toggle:files"), files, "and its neighbours")
            verify(toggle.checked)
            verify(toggle.activeFocus, "the keyboard focus stays on it")
        }

        function test_a_phone_coming_near_or_going_keeps_the_switches() {
            allowStorage()
            const toggle = storageToggle()
            DeviceList.setProperty(0, "proximity", "near")
            DeviceList.setProperty(0, "online", false)
            tryVerify(() => logic.devices.length === 1 && !logic.devices[0].online)
            waitForRendering(cards, 500)
            compare(storageToggle(), toggle, "the card wasn't made again")
            DeviceList.setProperty(0, "name", "Pixel 10")
            tryVerify(() => logic.devices[0].name === "Pixel 10")
            waitForRendering(cards, 500)
            compare(storageToggle(), toggle)
            compare(storageToggle().label, "Show the phone in File Explorer")
        }

        function test_a_slow_write_holds_the_switch_until_it_lands() {
            allowStorage()
            AppController.holdDeviceToggles = true
            const toggle = storageToggle()
            mouseClick(toggle)
            compare(AppController.heldDeviceToggles.length, 1)
            verify(toggle.shownOn, "it moved on the click")
            verify(!toggle.checked)
            verify(toggle.pending)
            AppController.finishDeviceToggles()
            tryVerify(() => toggle.checked && !toggle.pending)
            verify(toggle.shownOn)
            compare(storageToggle(), toggle)
        }

        function test_a_failed_write_eases_back_and_says_why() {
            allowStorage()
            AppController.holdDeviceToggles = true
            const toggle = storageToggle()
            mouseClick(toggle)
            verify(toggle.shownOn)
            AppController.failDeviceToggle("Couldn't save the change")
            verify(!toggle.shownOn)
            verify(!toggle.pending)
            compare(toggle.failure, "Couldn't save the change")
            // Only this switch: its neighbour on the card says nothing.
            compare(findChild(cards, "toggle:files").failure, "")
        }

        function test_a_missing_permission_names_it_and_asks_for_it() {
            AppController.featureStates = {
                "p1:files.storage": { state: "locked", action: "grantPermission", target: "storage" },
                "p1:files.send": { state: "available" }
            }
            AppController.capsRevision++
            tryCompare(storageRow(), "reason", "Needs Storage on Pixel 9")
            mouseClick(storageAsk())
            compare(AppController.asks, ["p1|permission:storage"])
        }

        function test_the_header_chip_is_for_problems_with_switched_on_rows_only() {
            // Off and blocked: quiet.
            compare(logic.sectionStatus(root.rows).kind, "")
            AppController.setDeviceToggle("p1", "storage", true)
            compare(logic.sectionStatus(root.rows).kind, "need")
            compare(logic.sectionStatus(root.rows).text, "Needs permission")
            // Works with a limit.
            AppController.featureStates = {
                "p1:files.storage": { state: "available" },
                "p1:files.send": { state: "partial", limit: "clipboard.limit.manual" }
            }
            AppController.capsRevision++
            compare(logic.sectionStatus(root.rows).kind, "limited")
            // Only the power level holds it back: no chip.
            AppController.featureStates = {
                "p1:files.storage": { state: "locked", action: "raisePower", target: "elevated" },
                "p1:files.send": { state: "available" }
            }
            AppController.capsRevision++
            compare(logic.sectionStatus(root.rows).kind, "")
        }

        // The call sound and voice chat features, and the switch on or off.
        function setCallAudio(audio, app, on) {
            AppController.deviceTogglesFor = { p1: [{ name: "call_audio", on: on }] }
            AppController.featureStates = { "p1:calls.audio": audio, "p1:calls.audio_app": app }
            AppController.capsRevision++
            waitForRendering(callCards, 500)
        }
        function callRow() { return findChild(callCards, "row:call_audio") }
        function callToggle() { return findChild(callCards, "toggle:call_audio") }

        function test_a_phone_with_voice_chats_only_can_talk_through_this_pc_data() {
            return [
                { tag: "no Phone permission", audio: { state: "locked", action: "grantPermission", target: "phone" } },
                { tag: "no call sound", audio: { state: "unsupported", reason: "android:12" } }
            ]
        }

        function test_a_phone_with_voice_chats_only_can_talk_through_this_pc(data) {
            setCallAudio(data.audio, { state: "available" }, false)
            tryCompare(callRow(), "reason", "")
            verify(!callRow().dimmed)
            verify(callToggle().visible)
            verify(callToggle().enabled)
            tryVerify(() => !findChild(callCards, "ask:call_audio"))
            // On, it raises no chip either.
            setCallAudio(data.audio, { state: "available" }, true)
            compare(logic.sectionStatus(root.callRows).kind, "")
        }

        function test_talk_through_this_pc_with_neither_says_what_to_fix() {
            // Call sound needs the Phone permission, voice chats can't work: the permission.
            setCallAudio({ state: "locked", action: "grantPermission", target: "phone" },
                         { state: "unsupported", reason: "android:12" }, false)
            tryCompare(callRow(), "reason", "Needs Phone on Pixel 9")
            verify(callRow().dimmed)
            verify(!callToggle().enabled)
            tryVerify(() => findChild(callCards, "ask:call_audio"))
            compare(logic.sectionStatus(root.callRows).kind, "")
            setCallAudio({ state: "locked", action: "grantPermission", target: "phone" },
                         { state: "unsupported", reason: "android:12" }, true)
            compare(logic.sectionStatus(root.callRows).kind, "need")
            // The other way round: still the one the phone can fix.
            setCallAudio({ state: "unsupported", reason: "android:12" },
                         { state: "locked", action: "allowOnPhone", target: "call_audio" }, false)
            tryCompare(callRow(), "reason", "Waiting for Pixel 9 to allow this")
            verify(!callToggle().enabled)
            // Neither can work on this phone: no dead switch.
            setCallAudio({ state: "unsupported", reason: "android:12" },
                         { state: "unsupported", reason: "android:10" }, false)
            tryCompare(callRow(), "reason", "Not on Pixel 9: needs Android 12")
            verify(!callToggle().visible)
        }

        function test_another_pc_gets_only_its_rows() {
            DeviceList.clear()
            AppController.deviceTogglesFor = { pc1: [{ name: "storage", on: false }, { name: "files", on: true }] }
            DeviceList.append({ deviceId: "pc1", name: "Studio PC", kind: "desktop", os: "windows", online: true,
                                 proximity: "", awayControl: false })
            tryVerify(() => logic.devices.length === 1 && logic.devices[0].id === "pc1")
            compare(logic.devices[0].role, "pc")
            waitForRendering(cards, 500)
            verify(findChild(cards, "row:files"))
            compare(findChild(cards, "row:storage"), null)
        }

        function test_a_phone_and_another_pc_each_get_their_own_links_switch() {
            AppController.deviceTogglesFor = { p1: [{ name: "links", on: true }] }
            AppController.featureStates = { "p1:device.links_to_pc": { state: "available" } }
            AppController.capsRevision++
            waitForRendering(cards, 500)
            compare(findChild(cards, "row:links").title, "Open links from this phone")

            DeviceList.clear()
            AppController.deviceTogglesFor = { pc1: [{ name: "links", on: true }] }
            DeviceList.append({ deviceId: "pc1", name: "Studio PC", kind: "laptop", os: "macos", online: false,
                                 proximity: "", awayControl: false })
            tryVerify(() => logic.devices.length === 1 && logic.devices[0].role === "pc")
            waitForRendering(cards, 500)
            const row = findChild(cards, "row:links")
            compare(row.title, "Open links from this PC")
            // No feature behind it: a plain switch, offline or not.
            compare(row.reason, "")
            verify(!row.dimmed)
            const toggle = findChild(cards, "toggle:links")
            verify(toggle.enabled)
            mouseClick(toggle)
            compare(AppController.deviceToggles("pc1")[0].on, false)
        }

        // The only device is another PC, with "Share PC screen" as given.
        function anotherPc(shares) {
            DeviceList.clear()
            AppController.deviceTogglesFor = { pc1: [{ name: "pc_mirror", on: shares }] }
            DeviceList.append({ deviceId: "pc1", name: "Studio PC", kind: "desktop", os: "windows", online: true,
                                 proximity: "", awayControl: false })
            tryVerify(() => logic.devices.length === 1 && logic.devices[0].id === "pc1")
        }

        function test_another_pc_allowed_to_see_the_screen_can_be_turned_off() {
            anotherPc(true)
            tryVerify(() => findChild(screenCards, "row:pc_mirror"))
            waitForRendering(screenCards, 500)
            compare(findChild(screenCards, "row:pc_mirror").title, "See this PC's screen")
            compare(findChild(screenCards, "phoneExtra"), null)
            const toggle = findChild(screenCards, "toggle:pc_mirror")
            verify(toggle.checked && toggle.enabled)
            mouseClick(toggle)
            compare(AppController.deviceToggles("pc1")[0].on, false)
            tryVerify(() => !findChild(screenCards, "row:pc_mirror"))
            tryCompare(screenCards, "height", 0)
        }

        function test_another_pc_is_never_offered_the_screen() {
            anotherPc(false)
            waitForRendering(root, 500)
            compare(findChild(screenCards, "row:pc_mirror"), null)
            compare(findChild(screenCards, "phoneExtra"), null)
            tryCompare(screenCards, "height", 0)
        }

        function test_a_phone_keeps_its_screen_switch_while_off() {
            AppController.deviceTogglesFor = { p1: [{ name: "pc_mirror", on: false }] }
            AppController.togglesRevision++
            tryVerify(() => findChild(screenCards, "row:pc_mirror"))
            compare(findChild(screenCards, "row:pc_mirror").title, "Share PC screen to phone")
            verify(findChild(screenCards, "phoneExtra"))
        }

        // Where the middle of the words is drawn, in root's coordinates.
        function textMiddle(words) {
            const offset = words.verticalAlignment === Text.AlignVCenter ? (words.height - words.contentHeight) / 2
                : words.verticalAlignment === Text.AlignBottom ? words.height - words.contentHeight : 0
            return words.mapToItem(root, 0, offset + words.contentHeight / 2).y
        }
        function middle(item) { return item.mapToItem(root, 0, item.height / 2).y }

        function test_the_uses_line_has_its_permissions_link_level_with_the_words() {
            const line = findChild(usesCards, "usesLine")
            verify(line)
            tryVerify(() => line.visible)
            const words = findChild(line, "relatedWords")
            const link = findChild(line, "relatedLink")
            compare(words.text, "Uses Phone and Contacts on your phones.")
            compare(link.text, "Permissions")
            verify(link.height > words.contentHeight, "the link is a button, taller than the text")
            verify(Math.abs(textMiddle(words) - middle(link)) <= 1,
                   "words at " + textMiddle(words) + ", link at " + middle(link))
            let opened = 0
            const count = () => opened++
            usesCards.openPermissions.connect(count)
            mouseClick(link)
            usesCards.openPermissions.disconnect(count)
            compare(opened, 1)
        }

        function test_two_related_settings_share_one_footer() {
            const more = findChild(twoLinks, "relatedMore")
            verify(more.visible)
            // The second line sits right under the first, inside the one footer.
            compare(twoLinks.height, more.y + more.height)
            verify(more.y > 0)
            const moreLink = findChild(more, "relatedLink")
            compare(moreLink.text, "Files")
            mouseClick(moreLink)
            compare(twoLinks.opened, "files")
            const first = twoLinks.children[0]
            mouseClick(findChild(first, "relatedLink"))
            compare(twoLinks.opened, "storage")
        }

        function test_a_single_related_setting_has_no_empty_second_line() {
            const line = findChild(usesCards, "usesLine")
            tryVerify(() => line.visible)
            verify(!findChild(line, "relatedMore").visible)
            const first = line.children[0]
            compare(line.height, first.height)
        }

        function test_no_devices_says_to_pair_one() {
            DeviceList.clear()
            tryVerify(() => logic.devices.length === 0)
            compare(findChild(cards, "row:storage"), null)
        }
    }

    TestCase {
        name: "SettingsLinks"

        function test_old_links_open_where_the_setting_lives_now_data() {
            return [
                { tag: "camera and audio", section: "camera_audio", row: "", to: "camera" },
                { tag: "speaker", section: "camera_audio", row: "speaker", to: "sound" },
                { tag: "webcam", section: "camera_audio", row: "webcam", to: "camera" },
                { tag: "files and sync", section: "files_sync", row: "", to: "files" },
                { tag: "folder sync", section: "files_sync", row: "folder_sync", to: "files" },
                { tag: "island", section: "general", row: "island", to: "general" },
                { tag: "mark read", section: "general", row: "mark-read-on-phone", to: "messages" },
                { tag: "toolbar", section: "general", row: "toolbar-layout", to: "screen" },
                { tag: "own name", section: "general", row: "own-name", to: "devices" },
                { tag: "play one at a time", section: "general", row: "play-one-at-a-time", to: "sound" },
                { tag: "unlock", section: "devices", row: "unlock-pc", to: "lock_wake" },
                { tag: "beside", section: "devices", row: "beside-this-pc", to: "control" },
                { tag: "wake on LAN", section: "connection", row: "wol", to: "lock_wake" },
                { tag: "passwords", section: "storage", row: "passwords", to: "clipboard" },
                { tag: "community", section: "support", row: "", to: "help" },
                { tag: "report", section: "report", row: "", to: "help" },
                { tag: "old clipboard alias", section: "clipboard", row: "", to: "clipboard" },
                { tag: "old automation alias", section: "automation", row: "", to: "shortcuts" },
                { tag: "a new section", section: "permissions", row: "", to: "permissions" }
            ]
        }

        function test_old_links_open_where_the_setting_lives_now(data) {
            compare(logic.resolveTarget(data.section, data.row).section, data.to)
        }

        function test_report_opens_its_row() {
            compare(logic.resolveTarget("report", "").row, "report")
        }
    }
}
