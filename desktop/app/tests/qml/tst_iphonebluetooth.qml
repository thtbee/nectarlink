// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// "iPhone over Bluetooth (Preview)": the page that sets it up and says how it
// stands, and every place that leads there or shows what comes over it.
Item {
    id: root
    width: 1100
    height: 900

    SettingsLogic { id: settingsLogic }
    Component { id: sheetComponent; IphoneBluetoothSheet {} }
    Component { id: chipComponent; LockChip { maxWidth: 400 } }
    Component { id: notificationsComponent; NotificationsPage { width: root.width; height: root.height; active: true; deviceId: "iphone" } }
    Component {
        id: cardsComponent
        FeatureDeviceCards {
            width: 600
            logic: settingsLogic
            rows: [{ toggle: "notifications", feature: "notifications.mirror", title: "Notifications", kinds: ["phone"] },
                   { toggle: "calls", feature: "calls.alerts", title: "Calls", kinds: ["phone"] }]
        }
    }

    TestCase {
        name: "IphoneBluetooth"
        when: windowShown

        readonly property var toSetUp: ({ state: "locked", action: "setUpBluetooth", target: "", minutes: 5 })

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
        function texts(item, into) {
            const out = into || []
            if (!item || !item.visible) return out
            if (typeof item.text === "string" && item.text.length > 0) out.push(item.text)
            const kids = item.children || []
            for (let i = 0; i < kids.length; i++) texts(kids[i], out)
            return out
        }
        function make(component) {
            const item = createTemporaryObject(component, root)
            verify(item)
            waitForRendering(item, 300)
            return item
        }
        // The page for an iPhone that stands like `view` (null: not set up).
        function open(view) {
            IphoneBluetooth.views = view ? { iphone: view } : {}
            IphoneBluetooth.revision++
            const sheet = make(sheetComponent)
            IphoneBluetooth.shown = "iphone"
            tryVerify(() => sheet.opened && sheet.entrance === 1)
            return sheet
        }
        function change(view) {
            IphoneBluetooth.views = { iphone: view }
            IphoneBluetooth.revision++
        }
        function bridge(status, changes) {
            return Object.assign({ name: "Anna's iPhone", status: status, notifications: "on", media: "on", battery: "on",
                                   heard: false, worked: false, level: 80 }, changes || {})
        }
        function setUp(step, changes) {
            IphoneBluetooth.setup = JSON.stringify(Object.assign({ device: "iphone", step: step, code: "", reason: "", phones: [] }, changes || {}))
        }
        // Once it's there and stays where it is: the card and its rows move
        // when something in them comes or goes.
        function press(item) {
            tryVerify(() => item.visible && item.width > 0 && item.interactive, 3000, item.objectName + " can be pressed")
            let last = ""
            for (let same = 0, turns = 0; same < 3 && turns < 40; turns++) {
                const at = item.mapToItem(root, 0, 0)
                same = last === at.x + "," + at.y ? same + 1 : 0
                last = at.x + "," + at.y
                wait(30)
            }
            mouseClick(item)
        }
        function device(id, changes) {
            return Object.assign({
                deviceId: id, name: "Pixel", rawName: "", hasNickname: false, kind: "phone", os: "android", osVersion: "16",
                model: "", online: true, asleep: false, sleeps: false, path: "lan", rttMs: 12, battery: 80, charging: false,
                batteryPlugged: "", batteryFullIn: -1, batteryUnplugAt: 0, batteryPlugInAt: 0, cellBars: -1, cellType: "",
                wifiBars: 3, power: "basic", lastSeen: 1700000000, pairedAt: 0, accent: "", screen: "", reconnect: true,
                proximity: "", proximityReason: "", removedByPeer: false, notifyHeldAway: false, awayNotify: true,
                awayControl: false, proximityLevel: "room", proximityRssi: -999
            }, changes || {})
        }

        function init() {
            IphoneBluetooth.reset()
            DeviceList.clear()
            DeviceList.append(device("pixel"))
            DeviceList.append(device("iphone", { name: "Anna's iPhone", os: "ios", online: false, asleep: true, sleeps: true }))
            DeviceList.revision += 1
            NotificationList.reset()
            AppController.featureStates = ({ "iphone:notifications.mirror": toSetUp, "iphone:calls.alerts": toSetUp })
            AppController.capsRevision += 1
            AppController.deviceTogglesFor = { iphone: [{ name: "notifications", on: true }, { name: "calls", on: true }] }
            AppController.asks = []
        }
        function cleanup() {
            IphoneBluetooth.reset()
            DeviceList.clear()
            DeviceList.revision += 1
            AppController.featureStates = ({})
            AppController.capsRevision += 1
        }

        function test_it_says_what_bluetooth_cant_do_before_anything_else() {
            const sheet = open(null)
            verify(find(sheet, "intro").visible)
            verify(find(sheet, "limits").text.indexOf("no replies to notifications, no pictures") >= 0)
            verify(texts(sheet).indexOf("Preview") >= 0)
            verify(!find(sheet, "status").visible)
            press(find(sheet, "bluetoothFind"))
            compare(IphoneBluetooth.calls, ["look:iphone"])
        }

        function test_the_iphone_is_found_and_the_numbers_are_compared() {
            const sheet = open(null)
            setUp("looking", { phones: [{ address: "A4:83", name: "Anna's iPhone", paired: false }, { address: "B0:01", name: "", paired: true }] })
            verify(find(sheet, "looking").visible && !find(sheet, "intro").visible)
            tryVerify(() => texts(sheet).indexOf("Paired with this PC already") >= 0)
            verify(texts(sheet).indexOf("B0:01") >= 0, "one without a name goes by its address")
            press(find(sheet, "choose:A4:83"))
            compare(IphoneBluetooth.calls, ["choose:A4:83"])
            setUp("pairing")
            verify(find(sheet, "pairing").visible)
            setUp("code", { code: "048213" })
            verify(texts(sheet).indexOf("Does the iPhone show this number?") >= 0)
            verify(!find(sheet, "bluetoothClose").visible, "it asks yes or no")
            const same = find(sheet, "codeSame")
            verify(!same.interactive, "not at once: the question came up under the pointer")
            press(same)
            press(find(sheet, "codeDiffers"))
            compare(IphoneBluetooth.calls.slice(1), ["answer:true", "answer:false"])
        }

        function test_every_failure_has_its_next_step_data() {
            return ["bluetooth", "declined", "timedOut", "notFound", "knownThere", "failed"].map(reason => ({ tag: reason }))
        }
        function test_every_failure_has_its_next_step(data) {
            const sheet = open(null)
            setUp("failed", { reason: data.tag })
            verify(find(sheet, "failed").text.length > 20)
            verify(find(sheet, "systemSettings").visible)
            press(find(sheet, "bluetoothFind"))
            compare(IphoneBluetooth.calls, ["look:iphone"])
        }

        function test_another_iphones_setup_isnt_this_ones() {
            const sheet = open(null)
            IphoneBluetooth.setup = JSON.stringify({ device: "other", step: "code", code: "111111", reason: "", phones: [] })
            verify(find(sheet, "intro").visible && !find(sheet, "code").visible)
        }

        function test_every_state_has_words() {
            const sheet = open(bridge("starting"))
            const title = find(sheet, "statusTitle")
            const seen = {}
            for (const status of ["starting", "noBluetooth", "bluetoothOff", "notPaired", "away", "noNotifications", "connected"]) {
                change(bridge(status, { worked: true }))
                verify(title.text.length > 0 && seen[title.text] === undefined, status)
                seen[title.text] = true
            }
            change(bridge("away"))
            press(find(sheet, "bluetoothRetry"))
            change(bridge("bluetoothOff"))
            press(find(sheet, "systemSettings"))
            change(bridge("notPaired"))
            press(find(sheet, "bluetoothFind"))
            press(find(sheet, "bluetoothRemove"))
            compare(IphoneBluetooth.calls, ["retry", "systemSettings", "look:iphone", "remove:iphone"])
        }

        function test_the_steps_show_until_the_first_notification() {
            const sheet = open(bridge("connected"))
            const steps = find(sheet, "phoneSteps")
            verify(steps.visible)
            compare(find(sheet, "statusTitle").text, "Connected. No notification has come yet.")
            change(bridge("connected", { heard: true }))
            verify(!steps.visible)
            compare(find(sheet, "statusTitle").text, "Connected. Notifications come in.")
            // It worked before, and nothing came yet since it's back.
            change(bridge("connected", { worked: true }))
            verify(!steps.visible)
            // Turned off on the iPhone: the steps say where it's turned on.
            change(bridge("connected", { worked: true, notifications: "blocked" }))
            verify(steps.visible)
            verify(texts(sheet).some(t => t.indexOf("not allowed yet") >= 0))
        }

        function test_an_old_pairing_is_to_be_forgotten_on_both_sides() {
            const sheet = open(bridge("noNotifications", { notifications: "missing" }))
            verify(find(sheet, "statusHint").text.indexOf("Remove the pairing on both sides") === 0)
            verify(!find(sheet, "phoneSteps").visible)
            verify(find(sheet, "systemSettings").visible)
        }

        function test_phone_link_is_named_and_left_to_the_user() {
            const sheet = open(bridge("connected", { heard: true }))
            const note = find(sheet, "phoneLink")
            verify(!note.visible)
            IphoneBluetooth.phoneLink = true
            verify(note.visible)
            press(find(sheet, "openStartup"))
            compare(IphoneBluetooth.calls, ["startupSettings"])
        }

        function test_closing_ends_a_search() {
            const sheet = open(null)
            setUp("looking")
            press(find(sheet, "bluetoothClose"))
            compare(IphoneBluetooth.calls, ["stopLooking"])
            verify(sheet.opened, "back to the start")
            press(find(sheet, "bluetoothClose"))
            tryVerify(() => !sheet.opened)
            compare(IphoneBluetooth.calls, ["stopLooking", "close"])
        }

        function test_texts_are_a_switch_of_their_own() {
            const sheet = open(bridge("connected", { worked: true }))
            const words = find(sheet, "textsWords")
            verify(!find(sheet, "textsToggle").checked && words.text.indexOf("Group texts") > 0)
            press(find(sheet, "textsToggle"))
            compare(IphoneBluetooth.calls, ["texts:iphone:true"])
            const seen = {}
            for (const texts of [{ texts: "setup", calls: "setup", here: false }, { texts: "blocked", calls: "on", here: false },
                                 { texts: "on", calls: "on", here: true }, { texts: "on", calls: "setup", here: false }]) {
                change(bridge("connected", { worked: true, texts: texts }))
                verify(find(sheet, "textsToggle").checked)
                compare(find(sheet, "bluetoothRetry").visible, texts.texts === "blocked")
                seen[words.text] = true
            }
            compare(Object.keys(seen).length, 4)
            IphoneBluetooth.calls = []
            press(find(sheet, "textsToggle"))
            compare(IphoneBluetooth.calls, ["texts:iphone:false"])
        }

        function test_calls_through_this_pc_only_where_it_can() {
            const sheet = open(bridge("connected", { worked: true, canCall: false }))
            verify(!find(sheet, "callsRow").visible)
            change(bridge("connected", { worked: true, canCall: true }))
            verify(find(sheet, "callsRow").visible && !find(sheet, "callsToggle").checked)
            press(find(sheet, "callsToggle"))
            compare(IphoneBluetooth.calls, ["calls:iphone:true"])
            const words = find(sheet, "callsWords")
            const seen = {}
            for (const calls of [{ calls: "setup", here: false }, { calls: "blocked", here: false }, { calls: "on", here: true }, { calls: "on", here: false }]) {
                change(bridge("connected", { worked: true, canCall: true, calls: calls }))
                verify(find(sheet, "callsToggle").checked)
                seen[words.text] = true
            }
            compare(Object.keys(seen).length, 4)
        }

        // ---- Everywhere else ----

        function test_the_chip_opens_the_iphones_page() {
            const chip = make(chipComponent)
            chip.feature = toSetUp
            compare(chip.label, "Set up Bluetooth")
            // Nothing said whose it is, or an Android phone's page: the iPhone's opens.
            chip.activate()
            chip.deviceId = "pixel"
            chip.activate()
            compare(IphoneBluetooth.calls, ["open:iphone", "open:iphone"])
        }

        function test_settings_offer_it_with_the_iphone_asleep() {
            tryVerify(() => settingsLogic.devices.length === 2)
            const section = make(cardsComponent)
            const rows = []
            const collect = (item) => {
                if (item.objectName === "row:notifications") rows.push(item)
                for (const kid of item.children || []) collect(kid)
            }
            collect(section)
            const row = rows.find(r => r.action.length > 0)
            verify(row, "a button though it isn't connected")
            compare(row.action, "Set up Anna's iPhone over Bluetooth")
            row.actionClicked()
            compare(IphoneBluetooth.calls, ["open:iphone"])
            compare(AppController.asks, [], "nothing is asked of the iPhone")

            AppController.featureStates = ({ "iphone:notifications.mirror": { state: "partial", limit: "notifications.limit.bluetooth" },
                                             "iphone:calls.alerts": { state: "partial", limit: "calls.limit.bluetooth" } })
            AppController.capsRevision += 1
            tryCompare(row, "reason", "Over Bluetooth: no replies and no pictures.")
            compare(settingsLogic.limitText("calls.limit.bluetooth", "Anna's iPhone", false),
                    "Over Bluetooth: answer, decline and end. The sound stays on Anna's iPhone.")
            verify(settingsLogic.limitText("media.limit.bluetooth", "Anna's iPhone", false).length > 0)
        }

        function test_the_notifications_page_offers_it_and_then_works() {
            const page = make(notificationsComponent)
            verify(texts(page).indexOf("Your iPhone's notifications, here too") >= 0)
            verify(texts(page).indexOf("Set up Bluetooth") >= 0)
            verify(texts(page).indexOf("Reconnect") < 0)
            verify(Iphone.emptyPages("iphone").indexOf("notifications") < 0, "it stays in the rail")
            AppController.featureStates = ({ "iphone:notifications.mirror": { state: "partial", limit: "notifications.limit.bluetooth" } })
            AppController.capsRevision += 1
            verify(page.notificationsAvailable)
            verify(texts(page).indexOf("No notifications yet") >= 0)
        }

        function test_its_battery_is_current_while_bluetooth_has_it() {
            verify(!Iphone.onBluetooth("iphone"))
            change(bridge("connected"))
            verify(Iphone.onBluetooth("iphone"))
            change(bridge("away"))
            verify(!Iphone.onBluetooth("iphone"))
        }

        function test_the_settings_row_says_how_it_stands() {
            const words = {}
            for (const status of ["connected", "away", "bluetoothOff", "notPaired", "starting"]) {
                change(bridge(status, { worked: true }))
                words[Iphone.bluetoothWords("iphone")] = status
            }
            compare(Object.keys(words).length, 5)
            change(bridge("connected"))
            compare(Iphone.bluetoothWords("iphone"), "Connected. One more step on the iPhone.")
            verify(Iphone.bluetoothWords("pixel").indexOf("without opening NectarLink") > 0)
        }
    }
}
