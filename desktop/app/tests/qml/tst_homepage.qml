// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Home as it is before its cards move to their own files: it loads with the
// stubs, a paired phone gets its page with every card Home knows, the cards
// its layout shows are on screen, and with no phone it asks to pair one.
Item {
    id: root
    width: 1100
    height: 900

    Item {
        id: mirrored
        anchors.fill: parent
        LayoutMirroring.enabled: true
        LayoutMirroring.childrenInherit: true
    }

    Component {
        id: pageComponent
        HomePage {
            width: root.width
            height: root.height
            active: true
        }
    }

    Component { id: spyComponent; SignalSpy {} }

    TestCase {
        name: "HomePage"
        when: windowShown

        // Every card a phone's Home has, by the ID its saved layout uses.
        readonly property var cardIds: [
            "call", "chat", "device", "localSend", "notifications", "nowPlaying",
            "phoneControls", "quickActions", "timeline", "transfers",
            "typeOnPhone", "webcam"
        ]

        function addPhone(path, changes) {
            const row = {
                deviceId: "phone-1", name: "Pixel 9", rawName: "Pixel 9", hasNickname: false,
                kind: "phone", os: "android", osVersion: "15", model: "Pixel 9", online: true,
                path: path || "lan", rttMs: 12, battery: 80, charging: false, batteryPlugged: "",
                batteryFullIn: -1, batteryUnplugAt: 0, batteryPlugInAt: 0, cellBars: -1, cellType: "", wifiBars: 3, power: "assist",
                lastSeen: 0, pairedAt: 0, accent: "", screen: "", reconnect: true,
                proximity: "", proximityReason: "", removedByPeer: false, notifyHeldAway: false, awayNotify: true,
                awayControl: true, proximityLevel: "room", proximityRssi: -999
            }
            for (const key in (changes || {}))
                row[key] = changes[key]
            DeviceList.append(row)
            DeviceList.revision += 1
        }

        function make() {
            const page = createTemporaryObject(pageComponent, root)
            verify(page, "HomePage loads with the stubs")
            return page
        }

        // The card frames on the page, as { id: frame }.
        function frames(item, into) {
            if (!item)
                return into
            if (typeof item.cardId === "string" && item.controller !== undefined && typeof item.shown === "boolean")
                into[item.cardId] = item
            const kids = item.children
            for (let i = 0; i < kids.length; i++)
                frames(kids[i], into)
            return into
        }

        function shownCards(page) {
            const all = frames(page, {})
            return Object.keys(all).filter((id) => all[id].visible).sort()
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
            TransferList.clear()
            Preferences.resetHomeStub()
            AppController.featureStates = ({})
            AppController.capsRevision += 1
            AppController.currentDevice = 0
        }

        function cleanup() {
            AppController.phoneToggleStates = ({})
            AppController.phoneToggleCalls = []
            AppController.phoneTogglesRevision += 1
            DeviceList.clear()
            DeviceList.revision += 1
            Preferences.resetHomeStub()
            TransferList.sendQueue = "[]"
            MediaList.clear()
            MediaList.revision += 1
            Preferences.theme = "bloom"
            Preferences.textSize = 100
            Diagnostics.doctorRuns = 0
            PhoneMic.phase = "off"
            PhoneMic.device = ""
            PhoneMic.asked = []
        }

        function find(item, name) {
            if (!item)
                return null
            if (item.objectName === name)
                return item
            const kids = item.children
            for (let i = 0; i < kids.length; i++) {
                const hit = find(kids[i], name)
                if (hit)
                    return hit
            }
            return null
        }

        function test_mirrored_tile_keeps_its_two_icons_apart() {
            addPhone()
            AppController.featureStates = ({ "files.send": { state: "available" } })
            AppController.capsRevision += 1
            const page = createTemporaryObject(pageComponent, mirrored)
            tryCompare(page, "currentDeviceId", "phone-1")
            const quick = frames(page, {})["quickActions"]
            function folderButton(item) {
                if (item.objectName === "actionTileSide" && item.iconPath === Icons.folder && item.visible)
                    return item
                for (const child of item.children) {
                    const found = folderButton(child)
                    if (found) return found
                }
                return null
            }
            tryVerify(() => !!folderButton(quick))
            const side = folderButton(quick)
            const icon = find(side.parent, "actionTileIcon")
            verify(icon)
            tryVerify(() => icon.mapToItem(side, 0, 0).x >= side.width)
        }

        function test_loads_without_script_errors() {
            failOnWarning(/ReferenceError/)
            failOnWarning(/TypeError/)
            // Not NotificationItem's: the stub NotificationList isn't a list
            // model, so Home's feed makes one delegate with no roles.
            failOnWarning(/^(?!.*NotificationItem\.qml).*Required property/)
            failOnWarning(/Unable to assign \[undefined\]/)
            addPhone()
            const page = make()
            wait(200)
            compare(page.currentDeviceId, "phone-1")
        }

        function test_switching_phones_keeps_only_one_grid_and_all_phone_ids() {
            addPhone()
            addPhone("lan", { deviceId: "phone-2", name: "Second" })
            addPhone("lan", { deviceId: "pc", kind: "desktop", os: "linux" })
            const page = make()
            compare(page.phoneIds(), ["phone-1", "phone-2"])
            compare(findChild(page, "homeNotifications").model.previewDevice, "phone-1")
            page.current = 1
            tryCompare(page, "currentDeviceId", "phone-2")
            compare(findChild(page, "homeNotifications").model.previewDevice, "phone-2")
            compare(NotificationList.previewDevice, "")
            page.current = 2
            tryCompare(page, "currentDeviceId", "pc")
            tryVerify(() => !findChild(page, "homeNotifications"))
            compare(Object.keys(frames(page, {})).length, 0)
        }

        // Emptied and filled again, the card grew and faded in at each return.
        function test_the_notifications_stay_while_home_is_hidden() {
            addPhone()
            const page = make()
            const model = findChild(page, "homeNotifications").model
            const limit = model.previewLimit
            verify(limit > 0)
            verify(!model.previewPaused)
            page.active = false
            verify(model.previewPaused, "nothing is read for a page nobody sees")
            compare(model.previewLimit, limit, "and its rows stay")
            page.active = true
            verify(!model.previewPaused)
        }

        function test_another_pcs_screen_opens_from_its_page() {
            Mirror.started = []
            addPhone("lan", { deviceId: "pc", name: "Studio", kind: "desktop", os: "windows" })
            AppController.featureStates = { "pc:pc.screen": { state: "available" } }
            AppController.capsRevision++
            const page = make()
            const windows = Mirror.windows
            const tile = findChild(page, "pcScreenTile")
            verify(tile.visible && tile.available && !tile.active)
            tile.clicked()
            compare(Mirror.started, ["pc"])
            Mirror.windows = JSON.stringify([{ key: "pc/0", device: "pc", session: 0, phase: "asking", pc: {} }])
            verify(tile.active, "lit while its window is open")
            Mirror.windows = JSON.stringify([{ key: "pc/0", device: "pc", session: 0, phase: "ended", pc: {} }])
            verify(!tile.active)
            Mirror.windows = windows
            AppController.featureStates = ({})
        }

        function test_a_mac_or_a_server_has_no_screen_to_see() {
            for (const [kind, os] of [["laptop", "macos"], ["server", "linux"]]) {
                DeviceList.clear()
                addPhone("lan", { deviceId: "pc", kind: kind, os: os })
                verify(!findChild(make(), "pcScreenTile").visible, os)
            }
        }

        function test_a_phone_has_every_home_card() {
            addPhone()
            const page = make()
            compare(Object.keys(frames(page, {})).sort(), cardIds)
        }

        function test_the_cards_its_layout_shows_are_on_screen() {
            addPhone()
            const page = make()
            // The test layout: Now playing sits in the phone card, and the
            // cards it leaves out stay hidden.
            tryCompare(page, "currentDeviceId", "phone-1")
            compare(shownCards(page), ["chat", "device", "notifications", "quickActions", "typeOnPhone"])
            verify(page.arrange !== null)
            compare(page.arrange.deviceId, "phone-1")
            verify(page.arrange.playerInDevice)
        }

        function test_the_live_cards_wait_out_of_sight_and_show_to_be_placed() {
            addPhone()
            // The stub's default as Rust loads it: the live cards at the top.
            const live = ["call", "webcam", "transfers"]
            const layout = JSON.parse(JSON.stringify(Preferences.homeCatalogData.default))
            layout.cards = live.map((id) => ({ id: id, lane: 0, size: "m", wide: true, "new": true, x: 0, w: 12 }))
                .concat(layout.cards)
            Preferences.homePut("phone-1", layout)
            Preferences.homeChanged()
            const page = make()
            tryCompare(page, "currentDeviceId", "phone-1")
            compare(shownCards(page), ["chat", "device", "notifications", "quickActions", "typeOnPhone"],
                    "nothing going on: none of them show")
            const all = frames(page, {})
            compare(all["device"].y, 0)

            TransferList.append({
                transferId: "t1", deviceName: "Pixel 9", incoming: false, recording: false, title: "photo.jpg",
                total: 100, done: 50, progress: 0.5, rate: 10, status: "running", reason: "", savedPath: ""
            })
            TransferList.active = 1
            tryVerify(() => all["transfers"].visible)
            compare(all["transfers"].y, 0, "at the top, as before")
            compare(all["transfers"].width, all["transfers"].parent.width, "across every column")
            tryVerify(() => all["device"].y > all["transfers"].height)
            verify(shownTexts(all["transfers"], []).indexOf("photo.jpg") >= 0)

            page.startCustomize()
            tryVerify(() => all["call"].visible && all["webcam"].visible)
            verify(all["call"].resting)
            verify(!all["transfers"].resting)
            verify(shownTexts(all["call"], []).indexOf("Shows during a call") >= 0)
            page.arrange.finishEditing()
            tryVerify(() => !all["call"].visible)
            TransferList.clear()
            TransferList.active = 0
        }

        // A phone's Home, the one with the webcam's controls on it.
        function deviceHome(item) {
            if (!item)
                return null
            if (typeof item.pickWebcam === "function")
                return item
            const kids = item.children
            for (let i = 0; i < kids.length; i++) {
                const found = deviceHome(kids[i])
                if (found)
                    return found
            }
            return null
        }

        // #1351: the webcam starts, stops and switches source from Home.
        function test_the_webcam_switches_source_from_home() {
            addPhone()
            AppController.featureStates = ({ "camera.webcam_screen": { state: "available" } })
            AppController.capsRevision += 1
            const page = make()
            tryCompare(page, "currentDeviceId", "phone-1")
            const home = deviceHome(page)
            verify(home, "the phone's Home has the webcam's controls")
            Webcam.reset()
            Webcam.phase = "idle"
            verify(!home.webcamOn)

            const keys = home.webcamEntries(true).filter(e => !e.separator).map(e => e.key)
            compare(keys, ["source:camera", "source:screen", "windows", "chooseVideo", "window", "settings"])

            home.pickWebcam("source:screen")
            compare(Webcam.sourceSelects, ["screen"])
            compare(Webcam.selectedPhones, ["phone-1"])
            compare(Webcam.starts, ["phone-1"], "a phone's source comes from this phone")

            Webcam.pcWindows = JSON.stringify([{ id: "w1", title: "Slides" }])
            compare(home.webcamWindowEntries().map(e => e.key), ["window:w1"])
            home.pickWebcam("window:w1")
            compare(Webcam.selectedPcWindows[0].id, "w1")
            compare(Webcam.starts, ["phone-1", ""], "a window on this PC belongs to no phone")

            Webcam.phase = "streaming"
            Webcam.activeSource = "pc_window"
            Webcam.activeDevice = ""
            verify(home.webcamOn, "a window streaming shows on the phone's Home")
            home.pickWebcam("window:w1")
            compare(Webcam.starts.length, 2, "the same source again doesn't start it again")
            verify(home.webcamEntries(true).every(e => e.key !== "window"), "no camera window for a PC window")
            compare(home.webcamSourceLabel("pc_window"), "Window: Slides")

            home.pickWebcam("settings")
            compare(AppController.highlightTarget, "settings:camera")
            AppController.highlightTarget = ""
            Webcam.reset()
        }

        function test_the_webcam_tile_starts_the_source_chosen_last() {
            addPhone()
            const page = make()
            tryCompare(page, "currentDeviceId", "phone-1")
            const home = deviceHome(page)
            Webcam.reset()
            Webcam.phase = "idle"
            Webcam.source = "pc_window"
            compare(home.webcamNext(), "camera")
            home.startWebcam()
            compare(Webcam.sourceSelects, [], "no window picked yet: this phone's camera, the setting kept")
            compare(Webcam.starts, ["phone-1"])

            Webcam.reset()
            Webcam.phase = "idle"
            Webcam.source = "screen"
            compare(home.webcamNext(), "camera", "this phone can't share its screen as a webcam")
            home.startWebcam()
            compare(Webcam.sourceSelects, [], "Phone screen stays chosen for the phones that can")
            compare(Webcam.starts, ["phone-1"])

            Webcam.reset()
            Webcam.phase = "idle"
            Webcam.source = "pc_window"
            Webcam.pcWindowId = "w1"
            home.startWebcam()
            compare(Webcam.sourceSelects, ["pc_window"])
            compare(Webcam.starts, [""])
            Webcam.reset()
        }

        function test_the_webcam_menu_takes_the_keyboard_and_gives_it_back() {
            addPhone()
            const page = make()
            tryCompare(page, "currentDeviceId", "phone-1")
            const home = deviceHome(page)
            Webcam.reset()
            Webcam.phase = "idle"
            const menu = find(page, "homeWebcamMenu")
            home.openWebcamMenu(home, 0, 20, true, false)
            verify(menu.opened)
            verify(!menu.fromKeyboard, "a click")
            compare(menu.returnFocus, null, "a click leaves focus where it was")
            menu.close()

            home.openWebcamMenu(home, 0, 20, true, true)
            verify(menu.opened)
            verify(menu.fromKeyboard, "from the keyboard")
            compare(menu.returnFocus, home, "Esc gives focus back to the button")
            menu.chosen("windows")
            tryVerify(() => menu.opened && menu.returnFocus === home, 1000,
                      "the window list opens the same way, still giving focus back")
            menu.close()
            compare(menu.from, home, "a pick gives focus back to the button too")
            Webcam.reset()
        }

        function test_the_webcam_menu_opens_the_window_list() {
            addPhone()
            const page = make()
            tryCompare(page, "currentDeviceId", "phone-1")
            const home = deviceHome(page)
            Webcam.reset()
            Webcam.phase = "idle"
            Webcam.pcWindows = JSON.stringify([{ id: "w1", title: "Slides" }, { id: "w2", title: "Notes" }])
            const menu = find(page, "homeWebcamMenu")
            verify(menu)
            const refreshes = Webcam.refreshWindowsCalls
            home.openWebcamMenu(home, 10, 10, true)
            verify(menu.opened)
            compare(Webcam.refreshWindowsCalls, refreshes + 1, "the windows are listed again")
            menu.chosen("windows")
            tryVerify(() => menu.opened && menu.entries.length === 2 && menu.entries[1].label === "Notes")
            menu.close()
            Webcam.pcWindows = "[]"
            compare(home.webcamWindowEntries()[0].enabled, false, "none open: said so")
            Webcam.reset()
        }

        // Nightly 6 on Windows 11: Send files on Home opened nothing and
        // logged nothing (#1328). Every press opens a picker through
        // PickerOpener, which logs it, and a later press while Qt still
        // counts the first as open brings up Qt's own picker. A double-click
        // leaves the first alone: it's still coming up (#1948).
        function test_send_files_always_reports_its_picker() {
            addPhone()
            AppController.featureStates = ({ "files.send": { state: "available" } })
            AppController.capsRevision += 1
            AppController.filePickerReports = []
            const page = make()
            tryCompare(page, "currentDeviceId", "phone-1")
            const quick = frames(page, {})["quickActions"]
            verify(quick && typeof quick.run === "function")
            quick.run("sendFiles")
            compare(AppController.filePickerReports.length, 1)
            const first = AppController.filePickerReports[0]
            compare(first.what, "send_files")
            verify(first.outcome === "opened" || first.outcome === "failed", first.outcome)
            if (first.outcome === "opened") {
                quick.run("sendFiles")
                compare(AppController.filePickerReports.length, 1)
                wait(1100)
                quick.run("sendFiles")
                compare(AppController.filePickerReports.length, 2)
                compare(AppController.filePickerReports[1].outcome, "fallback")
            }
            quick.runSide("sendFiles")
            const last = AppController.filePickerReports[AppController.filePickerReports.length - 1]
            compare(last.what, "send_folder")
            AppController.filePickerReports = []
        }

        // Phone controls' toggles in the page, found by icon.
        function phoneToggle(item, icon) {
            if (!item)
                return null
            if (typeof item.shownActive === "boolean" && item.iconPath === icon && item.visible)
                return item
            const kids = item.children
            for (let i = 0; i < kids.length; i++) {
                const found = phoneToggle(kids[i], icon)
                if (found)
                    return found
            }
            return null
        }

        function phoneSays(state) {
            AppController.phoneToggleStates = ({ "phone-1": state })
            AppController.phoneTogglesRevision += 1
        }

        // Nightly 5: every Phone controls toggle needed two presses, and lit
        // up the wrong way in between. One press asks the phone once.
        function test_phone_controls_one_press_one_change() {
            addPhone()
            const can = { state: "available" }
            AppController.featureStates = ({ "toggles.dnd": can, "toggles.flashlight": can, "toggles.wifi": can })
            AppController.capsRevision += 1
            AppController.phoneToggleCalls = []
            phoneSays({ dnd: false, flashlight: false, wifi: false, bluetooth: false })
            const layout = JSON.parse(JSON.stringify(Preferences.homeCatalogData.default))
            layout.cards.push({ id: "phoneControls", lane: 1, size: "m", items: ["dnd", "torch", "wifi"], x: 7, w: 5 })
            Preferences.homePut("phone-1", layout)
            Preferences.homeChanged()
            const page = make()
            tryCompare(page, "currentDeviceId", "phone-1")
            const card = frames(page, {})["phoneControls"]
            tryVerify(() => card.visible, 2000, "the card shows")
            tryVerify(() => phoneToggle(card, Icons.moon) !== null, 2000, "with its toggles")

            const dnd = phoneToggle(card, Icons.moon)
            verify(!dnd.shownActive)
            dnd.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Space)
            compare(AppController.phoneToggleCalls, [["phone-1", "dnd", "true"]], "one press turns it on")
            verify(dnd.shownActive)
            phoneSays({ dnd: true, flashlight: false, wifi: false, bluetooth: false })
            tryCompare(dnd, "_holding", false, 3000)
            verify(dnd.shownActive)
            keyClick(Qt.Key_Space)
            compare(AppController.phoneToggleCalls.length, 2)
            compare(AppController.phoneToggleCalls[1], ["phone-1", "dnd", "false"], "the next turns it off")
            verify(!dnd.shownActive)

            const torch = phoneToggle(card, Icons.flashlight)
            torch.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Space)
            compare(AppController.phoneToggleCalls[2], ["phone-1", "flashlight", "true"])

            // Wi-Fi off turns on at once; on, it asks before turning off.
            const wifi = phoneToggle(card, Icons.wifi)
            wifi.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Space)
            compare(AppController.phoneToggleCalls[3], ["phone-1", "wifi", "true"])
            verify(!card.confirmWifiOff, "turning it on doesn't ask")
            verify(wifi.shownActive)
            phoneSays({ dnd: false, flashlight: true, wifi: true, bluetooth: false })
            tryCompare(wifi, "_holding", false, 3000)
            keyClick(Qt.Key_Space)
            compare(AppController.phoneToggleCalls.length, 4, "turning it off asks first")
            verify(card.confirmWifiOff)
            verify(wifi.shownActive, "and it stays lit until confirmed")
            card.confirmWifiOff = false
        }

        // Phone as microphone in the card itself (#1658): why it can't be used
        // shows under the toggles, and a phone that declines puts it back.
        function test_phone_controls_microphone_data() {
            return [{ tag: "s", size: "s" }, { tag: "m", size: "m" }, { tag: "l", size: "l" }]
        }

        function test_phone_controls_microphone(data) {
            addPhone()
            PhoneMic.device = "phone-1"
            const old = { state: "locked", action: "updateApp", target: "" }
            AppController.featureStates = ({ "media.phone_mic": old })
            AppController.capsRevision += 1
            phoneSays({ ringer: "ring", dnd: false, flashlight: false, wifi: false, bluetooth: false })
            const layout = JSON.parse(JSON.stringify(Preferences.homeCatalogData.default))
            layout.cards.push({ id: "phoneControls", lane: 1, size: data.size, items: ["speaker", "phoneMic"], x: 7, w: 5 })
            Preferences.homePut("phone-1", layout)
            Preferences.homeChanged()
            const page = make()
            tryCompare(page, "currentDeviceId", "phone-1")
            const card = frames(page, {})["phoneControls"]
            tryVerify(() => card.visible && phoneToggle(card, Icons.mic) !== null, 2000, "the toggle shows")
            const mic = phoneToggle(card, Icons.mic)
            const why = "Update NectarLink on Pixel 9 to use its microphone."
            verify(!mic.available)
            tryVerify(() => shownTexts(card, []).indexOf(why) >= 0, 1000, "why, under the toggles")

            AppController.featureStates = ({ "media.phone_mic": { state: "available" } })
            AppController.capsRevision += 1
            tryCompare(mic, "available", true)
            verify(shownTexts(card, []).indexOf(why) < 0)
            mic.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Space)
            compare(PhoneMic.asked, ["start phone-1"])
            PhoneMic.phase = "asking"
            tryVerify(() => shownTexts(card, []).indexOf("Tap Start on Pixel 9.") >= 0)
            verify(mic.shownActive)
            // Not now on the phone.
            PhoneMic.phase = "off"
            tryCompare(mic, "shownActive", false, 500, "back at once")
            compare(mic.failure, "")
            verify(shownTexts(card, []).indexOf("Tap Start on Pixel 9.") < 0)
        }

        function test_the_phone_card_shows_its_name() {
            addPhone()
            const page = make()
            const device = frames(page, {})["device"]
            tryVerify(() => device.visible)
            verify(shownTexts(device, []).some((t) => t.indexOf("Pixel 9") >= 0), "the phone's name is on its card")
            compare(page.currentDeviceName, "Pixel 9")
        }

        // The long Bluetooth line is only its first word in its column, never under Now playing.
        function test_the_link_chip_stays_left_of_now_playing() {
            addPhone("bluetooth")
            const page = make()
            const device = frames(page, {})["device"]
            tryVerify(() => device.visible)
            const chip = find(device, "linkChip")
            const info = find(device, "deviceInfo")
            const divider = find(device, "deviceDivider")
            const player = find(device, "devicePlayer")
            verify(chip && info && divider && player)
            tryVerify(() => chip.width > 0)
            compare(chip.text, "Bluetooth")
            compare(chip.description, "Bluetooth: notifications, texts and calls", "a screen reader hears all of it")
            compare(divider.width, 1, "Now playing sits beside the details")
            const right = chip.mapToItem(page, chip.width, 0).x
            verify(right <= info.mapToItem(page, info.width, 0).x + 0.5, "the chip stays in its column")
            verify(right < divider.mapToItem(page, 0, 0).x, "the chip ends before the line")
            verify(right < player.mapToItem(page, 0, 0).x, "the chip ends before Now playing")
            compare(chip.width, chip.implicitWidth, "nothing of it is cut")
        }

        function test_the_link_chip_names_how_the_phone_is_reached_data() {
            return [
                { tag: "Wi-Fi", path: "lan", rttMs: 12, wifiBars: 3, cellBars: 2, text: "Wi‑Fi · 12 ms" },
                { tag: "slow", path: "lan", rttMs: 1880, wifiBars: 3, cellBars: 2, text: "Wi‑Fi" },
                { tag: "Bluetooth", path: "bluetooth", rttMs: 40, wifiBars: -1, cellBars: 3, text: "Bluetooth" },
                { tag: "hotspot", path: "lan", rttMs: 12, wifiBars: -1, cellBars: 3, text: "Hotspot · 12 ms" },
                { tag: "hotspot, no round trip yet", path: "lan", rttMs: 0, wifiBars: -1, cellBars: 3, text: "Hotspot" },
                { tag: "away on mobile data", path: "relay", rttMs: 80, wifiBars: -1, cellBars: 3, text: "Away · 80 ms" },
                { tag: "USB on mobile data", path: "usb", rttMs: 2, wifiBars: -1, cellBars: 3, text: "USB · 2 ms" }
            ]
        }

        // On the phone's own hotspot the phone isn't on Wi-Fi, but the chip
        // says Hotspot, never its mobile network such as 5G (#1351).
        function test_the_link_chip_names_how_the_phone_is_reached(data) {
            addPhone(data.path, { rttMs: data.rttMs, wifiBars: data.wifiBars, cellBars: data.cellBars, cellType: "5G" })
            const page = make()
            const device = frames(page, {})["device"]
            tryVerify(() => device.visible)
            const chip = find(device, "linkChip")
            verify(chip)
            tryCompare(chip, "text", data.text)
            compare(chip.Accessible.name, data.text)
            verify(chip.text.indexOf("5G") < 0, "the phone's mobile network isn't the link")
        }

        function rectOf(item, page) {
            const p = item.mapToItem(page, 0, 0)
            return { x: p.x, y: p.y, w: item.width, h: item.height }
        }

        function overlaps(a, b) {
            return a.x < b.x + b.w - 0.5 && b.x < a.x + a.w - 0.5
                && a.y < b.y + b.h - 0.5 && b.y < a.y + a.h - 0.5
        }

        function test_offline_actions_stay_clear_of_now_playing_data() {
            const rows = []
            const themes = ["bloom", "hive", "graphite", "glass", "fluent"]
            for (const theme of themes)
                for (const textSize of [100, 150])
                    for (const size of ["m", "l"])
                        rows.push({ tag: theme + " " + textSize + "% " + size, theme: theme, textSize: textSize, size: size })
            return rows
        }

        // Offline with something playing (#1366): "Stop reconnecting" and
        // "Troubleshoot" sit on their own row, both readable and clickable,
        // never on Now playing.
        function test_offline_actions_stay_clear_of_now_playing(data) {
            Preferences.theme = data.theme
            Preferences.textSize = data.textSize
            addPhone("lan", { online: false, reconnect: true, lastSeen: 1700000000, wifiBars: -1 })
            MediaList.append({
                deviceId: "phone-1", playerId: "spotify", app: "Spotify",
                title: "A song with a rather long title", artist: "Artist", art: "",
                playing: true, canPlay: true, canPause: true, canNext: true, canPrevious: true,
                canSeek: true, volumeSteps: false, duration: 196000, position: 1000, positionAt: 0
            })
            MediaList.revision += 1
            const page = make()
            const device = frames(page, {})["device"]
            tryVerify(() => device.visible)
            device.controller.setSize("device", data.size)
            tryCompare(device, "size", data.size)

            const actions = find(device, "deviceOfflineActions")
            const chip = find(device, "stopReconnectingChip")
            const button = find(device, "offlineActionButton")
            const info = find(device, "deviceInfo")
            const divider = find(device, "deviceDivider")
            const player = find(device, "devicePlayer")
            verify(actions && chip && button && info && divider && player)
            tryVerify(() => actions.visible && chip.visible && button.visible)
            tryVerify(() => player.height > 0, 2000, "Now playing shows")
            compare(chip.text, "Stop reconnecting")
            compare(button.text, "Troubleshoot")
            verify(chip.width > 0 && button.width > 0)

            // Until the row has laid them out.
            waitForPolish(page.Window.window)
            const playerRect = rectOf(player, page)
            const chipRect = rectOf(chip, page)
            const buttonRect = rectOf(button, page)
            const infoRight = info.mapToItem(page, info.width, 0).x
            verify(!overlaps(chipRect, playerRect), "Stop reconnecting stays off Now playing")
            verify(!overlaps(buttonRect, playerRect), "Troubleshoot stays off Now playing")
            verify(!overlaps(chipRect, buttonRect), "the two don't cover each other")
            verify(chipRect.x + chipRect.w <= infoRight + 0.5, "Stop reconnecting stays in the details")
            verify(buttonRect.x + buttonRect.w <= infoRight + 0.5, "Troubleshoot stays in the details")
            if (divider.width === 1) {
                const line = divider.mapToItem(page, 0, 0).x
                verify(chipRect.x + chipRect.w < line, "Stop reconnecting ends before the line")
                verify(buttonRect.x + buttonRect.w < line, "Troubleshoot ends before the line")
            }

            // What's under each one's middle is that one, not the player.
            mouseClick(button)
            compare(Diagnostics.doctorRuns, 1, "Troubleshoot takes the click")
        }

        // Online, the row isn't there and Disconnect stays by the link chip.
        function test_online_has_no_offline_actions() {
            addPhone()
            const page = make()
            const device = frames(page, {})["device"]
            tryVerify(() => device.visible)
            const actions = find(device, "deviceOfflineActions")
            verify(actions)
            verify(!actions.visible)
            verify(shownTexts(device, []).indexOf("Disconnect") >= 0, "Disconnect shows while online")
            verify(shownTexts(device, []).indexOf("Stop reconnecting") < 0)
        }

        // The whole name: smaller first, then on a second line, before any of it is cut.
        function test_a_long_name_wraps_before_it_is_cut() {
            addPhone("lan", { name: "The very long name of somebody's second work phone" })
            const page = make()
            const device = frames(page, {})["device"]
            tryVerify(() => device.visible)
            const name = find(device, "deviceName")
            tryCompare(name, "lineCount", 2)
            device.controller.setSize("device", "s")
            tryCompare(device, "size", "s")
            verify(shownTexts(device, []).indexOf("The very long name of somebody's second work phone") >= 0)
        }

        function test_the_small_phone_card_keeps_its_actions_inside_data() {
            const rows = []
            for (const theme of ["bloom", "hive", "graphite", "glass", "fluent"])
                for (const textSize of [100, 150])
                    for (const w of [4, 7, 12])
                        rows.push({ tag: [theme, textSize + "%", w].join(" "), theme: theme, textSize: textSize, w: w })
            return rows
        }

        // One row, or the actions under the name where they don't fit beside it.
        function test_the_small_phone_card_keeps_its_actions_inside(data) {
            Preferences.theme = data.theme
            Preferences.textSize = data.textSize
            addPhone("lan", { online: false, reconnect: true, lastSeen: 1700000000, wifiBars: -1 })
            const page = make()
            const device = frames(page, {})["device"]
            tryVerify(() => device.visible)
            device.controller.place("device", { index: 0, x: 0, w: data.w, size: "s" })
            tryCompare(device, "size", "s")
            waitForRendering(page, 500)
            const card = rectOf(device, page)
            const words = rectOf(find(device, "deviceRowText"), page)
            const actions = find(device, "deviceRowActions").children.filter(c => c.visible)
            compare(actions.length, 2)
            compare(actions.map(c => c.text), ["Troubleshoot", "Stop reconnecting"])
            const rects = actions.map(c => rectOf(c, page))
            for (const r of rects) {
                verify(r.w > 0 && r.x >= card.x && r.x + r.w <= card.x + card.w + 0.5 && r.y + r.h <= card.y + card.h + 0.5,
                       "inside the card")
                verify(!overlaps(r, words), "off the name")
            }
            verify(!overlaps(rects[0], rects[1]), "off each other")
            verify(words.w >= 139, "the name has room")
        }

        // After a Disconnect, Reconnect asks at once and says so.
        function test_reconnect_asks_at_once_and_says_so_data() {
            return [{ tag: "medium", size: "m", button: "offlineActionButton" },
                    { tag: "small", size: "s", button: "rowOfflineButton" }]
        }
        function test_reconnect_asks_at_once_and_says_so(data) {
            addPhone("lan", { online: false, reconnect: false, lastSeen: 1700000000, wifiBars: -1 })
            const page = make()
            const device = frames(page, {})["device"]
            tryVerify(() => device.visible)
            device.controller.setSize("device", data.size)
            tryCompare(device, "size", data.size)
            waitForRendering(page, 500)
            const calls = AppController.syncNowCalls
            const button = find(device, data.button)
            compare(button.text, "Reconnect")
            verify(shownTexts(device, []).indexOf("Stop reconnecting") < 0)
            mouseClick(button)
            compare(AppController.syncNowCalls, calls + 1)
            verify(button.busy)
            compare(button.text, "Reconnect")
            verify(shownTexts(device, []).some(t => t.indexOf("Looking for Pixel 9…") === 0))
        }

        // Reconnect and Stop reconnecting never take each other's place: clicking one
        // spot again and again left reconnecting off (#1688).
        function test_the_offline_actions_never_trade_places_data() {
            return [{ tag: "medium", size: "m", w: 12, row: "deviceOfflineActions", button: "offlineActionButton" },
                    { tag: "small, in one row", size: "s", w: 12, row: "deviceRowActions", button: "rowOfflineButton" },
                    { tag: "small, under the name", size: "s", w: 4, row: "deviceRowActions", button: "rowOfflineButton" }]
        }
        function test_the_offline_actions_never_trade_places(data) {
            addPhone("lan", { online: false, reconnect: true, lastSeen: 1700000000, wifiBars: -1 })
            const page = make()
            const device = frames(page, {})["device"]
            tryVerify(() => device.visible)
            device.controller.place("device", { index: 0, x: 0, w: data.w, size: data.size })
            tryCompare(device, "size", data.size)
            waitForRendering(page, 500)
            const button = find(device, data.button)
            const chip = find(device, data.row).children.find(c => c.visible && c.text === "Stop reconnecting")
            verify(chip)
            const stop = rectOf(chip, page)

            DeviceList.setProperty(0, "reconnect", false)
            DeviceList.revision += 1
            tryVerify(() => !chip.visible)
            tryCompare(button, "text", "Reconnect")
            waitForRendering(page, 500)
            verify(!overlaps(rectOf(button, page), { x: stop.x + stop.w / 2, y: stop.y + stop.h / 2, w: 1, h: 1 }),
                   "Reconnect isn't where Stop reconnecting was clicked")
            const again = rectOf(button, page)

            DeviceList.setProperty(0, "reconnect", true)
            DeviceList.revision += 1
            tryVerify(() => chip.visible)
            waitForRendering(page, 500)
            verify(!overlaps(rectOf(chip, page), { x: again.x + again.w / 2, y: again.y + again.h / 2, w: 1, h: 1 }),
                   "Stop reconnecting isn't where Reconnect was clicked")
        }

        // Removed on the phone, waiting won't bring it back: the card says what will.
        function test_a_phone_that_removed_this_pc_says_so() {
            addPhone("lan", { online: false, reconnect: true, removedByPeer: true, lastSeen: 1700000000, wifiBars: -1 })
            const page = make()
            const device = frames(page, {})["device"]
            tryVerify(() => device.visible)
            const words = "Removed on Pixel 9. Pair again or remove it."
            verify(shownTexts(device, []).indexOf(words) >= 0)
            device.controller.setSize("device", "s")
            tryCompare(device, "size", "s")
            verify(shownTexts(device, []).indexOf(words) >= 0)
        }

        // "Show me" for something on Home rings its card, not the page.
        function test_show_me_rings_only_the_card() {
            addPhone()
            const page = make()
            tryCompare(page, "currentDeviceId", "phone-1")
            const all = frames(page, {})
            const ring = (card) => {
                for (const child of card.children) {
                    if (child.objectName === "cardFlash")
                        return child
                }
                return null
            }
            AppController.highlightTarget = "home:type_on_phone"
            tryVerify(() => ring(all["typeOnPhone"]).visible, 1000)
            verify(!ring(all["device"]).visible)
            AppController.highlightTarget = ""
            // What the phone card holds rings that card, and an action its tiles.
            AppController.highlightTarget = "home:media"
            tryVerify(() => ring(all["device"]).visible, 1000)
            AppController.highlightTarget = "home:mirror"
            tryVerify(() => ring(all["quickActions"]).visible, 1000)
            AppController.highlightTarget = ""
        }

        // Home no longer shows a "Waiting to send" banner when items are queued (#1300).
        function test_queued_items_do_not_shift_home_layout() {
            addPhone("bluetooth")
            const page = make()
            const item = (id, overBluetooth) => ({
                id: id, deviceId: "phone-1", deviceName: "Pixel 9", kind: "clipboard_image",
                icon: "clipboard", title: "Copied image", status: "waiting", reason: "",
                totalBytes: 805888, progress: 0, live: false, overBluetooth: overBluetooth
            })
            TransferList.sendQueue = JSON.stringify([item("q1", true), item("q2", false)])
            const all = frames(page, {})
            verify(!all["sendQueue"], "Waiting to send banner removed from Home")
            compare(all["device"].y, 0)
        }

        function test_without_a_phone_it_asks_to_pair_one() {
            const page = make()
            compare(shownCards(page), [])
            const texts = shownTexts(page, [])
            verify(texts.indexOf("No phone paired yet") >= 0)
            const asked = createTemporaryObject(spyComponent, root, { target: page, signalName: "pairRequested" })
            find(page, "pairPhone").clicked()
            compare(asked.count, 1)
            compare(page.currentDeviceId, "")
        }

        // The Try Hive card's sample comb keeps its own time and holds still
        // a while after the card shows, so an idle Home stops redrawing.
        function test_the_try_hive_sample_rests_on_an_idle_home() {
            Preferences.hiveInviteDismissed = false
            Appearance.reduceMotion = false
            try {
                const page = make()
                const comb = findChild(page, "hiveSampleComb")
                const awake = findChild(page, "hiveSampleAwake")
                verify(comb !== null && awake !== null)
                tryVerify(() => comb.visible, 2000, "the invitation shows")
                verify(comb.ownClock, "its own clock, not the app's")
                verify(comb.animate)
                verify(awake.running, "it plays when the card shows")
                awake.interval = 50
                awake.restart()
                tryCompare(awake, "running", false)
                verify(comb.paused, "then holds its frame")
                const held = comb.time
                wait(150)
                compare(comb.time, held, "and nothing redraws it")
            } finally {
                Appearance.reduceMotion = true
                Preferences.hiveInviteDismissed = true
            }
        }

        // #1303: the clipboard history sheet's Clear history keeps pinned clips,
        // as the Shelf's clears do. With only a pinned clip there's nothing to clear.
        function test_clear_history_keeps_pinned_clips() {
            addPhone()
            const page = make()
            const sheet = findChild(page, "homeClipboardSheet")
            const clear = findChild(page, "homeClearClipboard")
            verify(sheet !== null && clear !== null)
            const pinned = { id: "c1", kind: "text", text: "keep me", pinned: true, timestamp: 1, incoming: false }
            const recent = { id: "c2", kind: "text", text: "old", pinned: false, timestamp: 2, incoming: false }
            ClipboardOverlays.shelfCalls = []
            try {
                ClipboardHistory.setClips([pinned])
                sheet.open()
                tryVerify(() => sheet.opened, 2000, "the sheet opens")
                verify(!clear.visible, "only a pinned clip: nothing to clear")
                sheet.close()
                tryVerify(() => !sheet.opened, 2000, "the sheet closes")

                ClipboardHistory.setClips([pinned, recent])
                sheet.open()
                tryVerify(() => sheet.opened && clear.visible, 2000, "an unpinned clip can be cleared")
                clear.clicked()
                const names = ClipboardOverlays.shelfCalls.map(call => call.name)
                compare(names, ["clearUnpinned"], "clears what isn't pinned, never the pins")
            } finally {
                ClipboardHistory.setClips([])
                ClipboardOverlays.shelfCalls = []
            }
        }

        // Two quick taps on an item, so its TapHandler sees a double tap. Not
        // mouseDoubleClickSequence: QtTest moves its mouse clock on by 500 ms
        // after every release, past the double-click interval, so a TapHandler
        // never counts a second mouse tap (it ignores the synthetic DblClick).
        // Touch events carry real timestamps.
        function doubleTap(item) {
            for (let i = 0; i < 2; i++) {
                touchEvent(item).press(0, item, item.width / 2, item.height / 2).commit()
                touchEvent(item).release(0, item, item.width / 2, item.height / 2).commit()
            }
        }

        // #1285: double-clicking an item in Home's clipboard history sheet copies it,
        // while single-clicking leaves it alone.
        function test_double_click_copies_clipboard_history_sheet_item() {
            addPhone()
            const page = make()
            const sheet = findChild(page, "homeClipboardSheet")
            verify(sheet !== null)
            const textClip = { id: "c1", kind: "text", text: "copy me", pinned: false, timestamp: 1, incoming: true }
            const imgClip = { id: "c2", kind: "image", text: "", imageDataUrl: "", pinned: false, timestamp: 2, incoming: false }
            ClipboardOverlays.shelfCalls = []
            try {
                ClipboardHistory.setClips([textClip, imgClip])
                sheet.open()
                tryVerify(() => sheet.opened, 2000, "the sheet opens")
                const textArea = findChild(sheet, "homeClipCopyArea_c1")
                const imgArea = findChild(sheet, "homeClipCopyArea_c2")
                verify(textArea !== null && imgArea !== null)
                waitForRendering(textArea, 500)

                mouseClick(imgArea)
                compare(ClipboardOverlays.shelfCalls.length, 0)

                doubleTap(textArea)
                doubleTap(imgArea)
                compare(
                    ClipboardOverlays.shelfCalls.filter(c => c.name === "copyClip").map(c => c.args),
                    [["c1"], ["c2"]]
                )
            } finally {
                sheet.close()
                ClipboardHistory.setClips([])
                ClipboardOverlays.shelfCalls = []
            }
        }

        function test_nickname_input_is_accessible() {
            const page = make()
            const input = findChild(page, "nicknameInput")
            verify(input !== null)
            compare(input.Accessible.name, "Phone nickname")
        }
    }
}
