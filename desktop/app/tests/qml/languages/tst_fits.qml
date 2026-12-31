// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink
import "../../../qml/pages" as Pages

// Pages and sheets with their words in them: nothing written runs out of its
// row, its sheet or its panel. scripts/qml-tests.ps1 runs this once in
// English and then with every translation the app has.
Item {
    id: root
    width: 1120
    height: 800

    FontLoader { id: figtree; source: "../../../../../assets/fonts/Figtree.ttf" }

    Component {
        id: settings
        SettingsPage { width: root.width; height: root.height; active: true }
    }
    Component {
        id: pairing
        Pages.PairingPanel { width: 432; running: true }
    }
    Component {
        id: timeline
        Pages.TimelinePage { width: root.width; height: root.height; active: true }
    }
    NativeWindow { id: fakeWindow }
    Item { id: chatPage; property bool canClearChat: true }
    Component {
        id: topBar
        MainTopBar { window: fakeWindow; width: root.width }
    }
    Component { id: clearShelf; ShelfClearSheet {} }
    Component { id: deletePhotos; PhotosDeleteSheet { page: Item { property bool canTransfer: true; property string deviceId: "" } } }
    Component { id: resetDeck; DeckResetSheet { page: Item {} } }
    Component { id: bluetoothSheet; IphoneBluetoothSheet {} }
    Component { id: pairingSheet; DoorbellPairingSheet {} }

    TestCase {
        name: "Languages"
        when: windowShown

        function initTestCase() {
            tryCompare(figtree, "status", FontLoader.Ready)
        }

        function cleanup() {
            root.width = 1120
            Preferences.textSize = 100
            IphoneBluetooth.reset()
            Pairing.asking = false
            Pairing.askName = ""
            Pairing.blocker = ""
            Pairing.state = "hosting"
            DeviceList.clear()
            DeviceList.revision += 1
            TimelineModel.hasAny = false
            Prompts.pcMirrorActive = false
            Updater.canUpdate = false
            Updater.updateVersion = ""
            Prompts.pcMirrorDeviceName = ""
        }

        // Everything under `item` with a text of its own that shows. What a
        // view scrolls sideways is out of sight on purpose.
        function written(item, out) {
            const list = out || []
            for (const child of item.children || []) {
                if (!child.visible || child.width <= 0 || child.opacity === 0)
                    continue
                if (child.contentX !== undefined && child.contentWidth > child.width + 1)
                    continue
                if (typeof child.text === "string" && child.text.length > 0)
                    list.push(child)
                written(child, list)
            }
            return list
        }

        // What of it runs out of `box` sideways, in words for the failure.
        function outside(item, box) {
            const out = []
            for (const child of written(item)) {
                const x = child.mapToItem(box, 0, 0).x
                if (x < -1.5 || x + child.width > box.width + 1.5)
                    out.push("“" + child.text + "” from " + Math.round(x) + " to " + Math.round(x + child.width) + " in " + Math.round(box.width))
            }
            return out
        }

        function rows(item, out) {
            const list = out || []
            for (const child of item.children || []) {
                if (child.visible && child.fullRoom !== undefined && child.stackTrailing !== undefined)
                    list.push(child)
                rows(child, list)
            }
            return list
        }

        function addDevices() {
            for (const id of ["one", "two"]) {
                DeviceList.append({
                    deviceId: id, name: "Pixel 9 Pro XL", rawName: "Pixel 9 Pro XL", hasNickname: false,
                    kind: "phone", os: "android", osVersion: "15", model: "Pixel 9", online: true,
                    path: "lan", rttMs: 12, battery: 80, charging: false, batteryPlugged: "",
                    batteryFullIn: -1, cellBars: -1, cellType: "", wifiBars: 3, power: "assist",
                    lastSeen: 0, pairedAt: 0, accent: "", screen: "", reconnect: true,
                    proximity: "", proximityReason: "", notifyHeldAway: false, awayNotify: true,
                    awayControl: true, proximityLevel: "room", proximityRssi: -999
                })
            }
            DeviceList.revision += 1
        }

        // An iPhone that sleeps says more under its name than a phone that is away.
        function test_a_sleeping_iphones_words_stay_beside_unpair_data() {
            return [{ tag: "100 %", size: 100 }, { tag: "125 %", size: 125 }]
        }
        function test_a_sleeping_iphones_words_stay_beside_unpair(data) {
            Preferences.textSize = data.size
            DeviceList.append({
                deviceId: "iphone", name: "iPhone", rawName: "iPhone", hasNickname: false,
                kind: "phone", os: "ios", osVersion: "26", model: "", online: false, asleep: true, sleeps: true,
                path: "", rttMs: -1, battery: 80, charging: false, batteryPlugged: "",
                batteryFullIn: -1, cellBars: -1, cellType: "", wifiBars: 3, power: "basic",
                lastSeen: 0, pairedAt: 0, accent: "", screen: "", reconnect: true,
                proximity: "", proximityReason: "", notifyHeldAway: false, awayNotify: true,
                awayControl: false, proximityLevel: "room", proximityRssi: -999
            })
            DeviceList.revision += 1
            root.width = 784
            const page = createTemporaryObject(settings, root)
            tryVerify(() => page.categories.every((c) => page.sectionItem(c.id).loaded), 15000)
            page.showSection("devices")
            wait(20)
            const words = findChild(page, "deviceWords:iphone")
            verify(words)
            compare(outside(words, words).join("\n"), "")
        }

        function test_pairing_for_the_doorbell_data() {
            return [{ tag: "100 %", code: "482913", size: 100 }, { tag: "125 %", code: "482913", size: 125 }]
        }
        function test_pairing_for_the_doorbell(data) {
            Preferences.textSize = data.size
            IphoneBluetooth.pairing = JSON.stringify({ device: "iphone", code: data.code })
            const sheet = createTemporaryObject(pairingSheet, root)
            tryVerify(() => sheet.opened)
            wait(20)
            const body = findChild(sheet, "sheetBody")
            compare(outside(body, body).join("\n"), "")
        }

        function test_iphone_over_bluetooth_data() {
            const view = (status, changes) => ({ view: Object.assign({
                name: "iPhone", status: status, notifications: "on", media: "on", battery: "on",
                heard: false, worked: false, level: 80
            }, changes || {}) })
            const setup = (step, changes) => ({ setup: Object.assign({
                device: "iphone", step: step, code: "", reason: "", phones: []
            }, changes || {}) })
            const states = {
                "intro": {},
                "looking": setup("looking", { phones: [{ name: "iPhone", address: "AA:BB:CC:DD:EE:01", paired: true }] }),
                "pairing": setup("pairing"),
                "code": setup("code", { code: "482913" }),
                "failed": setup("failed", { reason: "knownThere" }),
                "one step left": view("connected", { media: "waiting" }),
                "not allowed": view("connected", { notifications: "blocked", media: "missing", battery: "missing", level: null }),
                "works": view("connected", { worked: true }),
                "calls through this PC": view("connected", { worked: true, canCall: true, calls: { calls: "blocked", here: false } }),
                "texts not allowed": view("connected", { worked: true, texts: { texts: "blocked", calls: "blocked", here: false } }),
                "no notifications": Object.assign(view("noNotifications", { notifications: "missing" }), { phoneLink: true }),
                "away": view("away"),
                "Bluetooth off": view("bluetoothOff"),
                "not paired": view("notPaired")
            }
            const out = []
            for (const size of [100, 125])
                for (const name of Object.keys(states))
                    out.push(Object.assign({ tag: name + ", " + size + " %", size: size }, states[name]))
            return out
        }
        function test_iphone_over_bluetooth(data) {
            Preferences.textSize = data.size
            IphoneBluetooth.reset()
            IphoneBluetooth.views = data.view ? { iphone: data.view } : {}
            IphoneBluetooth.setup = data.setup ? JSON.stringify(data.setup) : "null"
            IphoneBluetooth.phoneLink = data.phoneLink === true
            IphoneBluetooth.revision++
            const sheet = createTemporaryObject(bluetoothSheet, root)
            IphoneBluetooth.shown = "iphone"
            tryVerify(() => sheet.opened)
            wait(20)
            const body = findChild(sheet, "sheetBody")
            compare(outside(body, body).join("\n"), "")
        }

        // The smallest window, the default one and a wide one.
        function test_settings_rows_data() {
            return [{ tag: "smallest", width: 784 }, { tag: "default", width: 1024 }, { tag: "wide", width: 1400 }]
        }
        function test_settings_rows(data) {
            addDevices()
            root.width = data.width
            const page = createTemporaryObject(settings, root)
            tryVerify(() => page.categories.every((c) => page.sectionItem(c.id).loaded), 15000)
            const wrong = []
            for (const category of page.categories) {
                page.showSection(category.id)
                wait(20)
                for (const row of rows(page.sectionItem(category.id))) {
                    for (const out of outside(row, row))
                        wrong.push(category.id + ", " + row.title + ": " + out)
                }
            }
            compare(wrong.join("\n"), "")
        }

        function test_sheets_data() {
            return [
                { tag: "clear the Shelf", sheet: clearShelf },
                { tag: "delete photos", sheet: deletePhotos },
                { tag: "reset the Deck", sheet: resetDeck }
            ]
        }
        function test_sheets(data) {
            const sheet = createTemporaryObject(data.sheet, root)
            sheet.open()
            wait(20)
            const body = findChild(sheet, "sheetBody")
            compare(outside(body, body).join("\n"), "")
        }

        // The code, a device that asks beside its buttons, and everything that can be in the way.
        function test_pairing_in_every_state_data() {
            const rows = []
            for (const size of [100, 125])
                for (const compact of [false, true])
                    for (const state of ["code", "ask", "firewall", "public", "private", "network", "nearby", "comparing"])
                        rows.push({ tag: state + (compact ? " compact " : " ") + size, state: state, compact: compact, size: size })
            return rows
        }
        function test_pairing_in_every_state(data) {
            Preferences.textSize = data.size
            const panel = createTemporaryObject(pairing, root)
            panel.compact = data.compact
            panel.width = data.compact ? 520 : 432
            Pairing.askName = "Samsung Galaxy S26 Ultra"
            Pairing.asking = data.state === "ask"
            Pairing.blocker = data.state === "private" ? "public"
                : ["firewall", "public", "network"].indexOf(data.state) >= 0 ? data.state : ""
            Pairing.publicNetwork = data.state === "private" ? "FRITZ!Box 7590 5 GHz" : ""
            Pairing.state = data.state === "comparing" ? "comparing" : "hosting"
            panel.showNearby = data.state === "nearby"
            // Its longest words: the question.
            panel.asksPrivate = data.state === "private"
            wait(20)
            compare(outside(panel, panel).join("\n"), "")
            const ways = findChild(panel, "pairingOtherWays")
            compare(ways.visible, !data.compact && data.state !== "nearby" && data.state !== "comparing")
            for (const button of ways.children) {
                if (ways.visible && button.text)
                    verify(button.implicitHeight <= button.height, button.text)
            }
            for (const name of ["pairingAsk", "pairingBlocker"]) {
                const notice = findChild(panel, name)
                if (!notice.visible)
                    continue
                const words = findChild(notice, "noticeWords")
                verify(!words.truncated, words.text)
                const at = words.mapToItem(notice, 0, 0)
                verify(at.y >= 0 && at.y + words.height <= notice.height + 0.5, words.text)
            }
        }

        // The title bar in the smallest window, beside the rail and the window's
        // buttons: five devices, this PC's screen shared, an update waiting.
        function test_the_title_bar_at_the_smallest_window_data() {
            const rows = []
            for (const size of [100, 125])
                for (const page of ["home", "notifications", "photos", "adb", "chat"])
                    rows.push({ tag: page + " " + size, page: page, size: size })
            return rows
        }
        function test_the_title_bar_at_the_smallest_window(data) {
            Preferences.textSize = data.size
            for (let i = 0; i < 5; i++)
                DeviceList.append({ deviceId: "dev-" + i, name: "Samsung Galaxy S26 Ultra " + i, kind: "phone", online: true })
            DeviceList.revision += 1
            fakeWindow.page = data.page
            fakeWindow.currentPage = data.page === "chat" ? chatPage : null
            fakeWindow.currentDeviceName = "Samsung Galaxy S26 Ultra"
            Prompts.pcMirrorDeviceName = "Samsung Galaxy S26 Ultra"
            Prompts.pcMirrorActive = true
            Updater.canUpdate = true
            Updater.updateVersion = "Nightly 12 (Amber Clover)"
            root.width = Theme.layout.minWindow[0] - Theme.railWidth - 3 * 46
            const bar = createTemporaryObject(topBar, root)
            wait(20)
            compare(outside(bar, bar).join("\n"), "")
            const actions = findChild(bar, "topBarActions")
            const pieces = [findChild(bar, "pageTitle"), findChild(bar, "devicePillBar"), findChild(bar, "sharingPill"), actions]
                .filter(piece => piece.visible)
            for (let i = 1; i < pieces.length; i++)
                verify(pieces[i].x >= pieces[i - 1].x + pieces[i - 1].width + 11, pieces[i].objectName + " has its room")
            // A short word needs less.
            verify(pieces[0].width >= Math.min(40, bar.titleWidth), "the title still says something: " + pieces[0].width)
            for (const button of actions.children) {
                if (button.visible && button.hasText)
                    verify(button.width >= button.fullWidth - 0.5, button.text)
            }
        }

        function test_timeline_filters_at_the_smallest_window() {
            addDevices()
            root.width = 784
            TimelineModel.hasAny = true
            const page = createTemporaryObject(timeline, root)
            wait(20)
            const kinds = findChild(page, "timelineKinds")
            verify(kinds.visible)
            compare(outside(kinds, kinds).join("\n"), "")
        }
    }
}
