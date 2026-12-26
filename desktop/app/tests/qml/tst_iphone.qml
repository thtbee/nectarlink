// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A pretend iPhone all through the app: nothing it can't do is offered, the
// words are its own (no Elevated, no Android permission, no update), it's
// asleep instead of offline, and Photos works with one that shares chosen
// photos, answers slowly or falls asleep in the middle of a save.
Item {
    id: root
    width: 1100
    height: 900

    SettingsLogic { id: settingsLogic }

    Component { id: homeComponent; HomePage { width: root.width; height: root.height; active: true } }
    Component { id: photosComponent; PhotosPage { width: root.width; height: root.height; active: true; deviceId: "iphone"; deviceName: "Anna's iPhone" } }
    Component { id: callsComponent; CallsPage { width: root.width; height: root.height; active: true; deviceId: "iphone"; deviceName: "Anna's iPhone" } }
    Component { id: messagesComponent; MessagesPage { width: root.width; height: root.height; active: true; deviceId: "iphone"; deviceName: "Anna's iPhone" } }
    Component { id: notificationsComponent; NotificationsPage { width: root.width; height: root.height; active: true; deviceId: "iphone" } }
    Component { id: appsComponent; AppsPage { width: root.width; height: root.height; active: true; deviceId: "iphone"; deviceName: "Anna's iPhone" } }
    Component {
        id: cardsComponent
        FeatureDeviceCards {
            width: 600
            logic: settingsLogic
            rows: [
                { toggle: "notifications", feature: "notifications.mirror", title: "Notifications", kinds: ["phone"] },
                { toggle: "toggles", feature: "toggles.volume", title: "Phone controls", kinds: ["phone"] },
                { toggle: "media", feature: "media.phone_control", iphoneFeature: "media.pc_control", title: "Media", kinds: ["phone"] },
                { toggle: "clipboard", feature: ["clipboard.pc_to_phone", "clipboard.auto_phone_to_pc"], title: "Clipboard", kinds: ["phone"] }
            ]
        }
    }
    Component { id: permissionsComponent; PermissionsSection { width: 600; logic: settingsLogic } }
    Component { id: queueComponent; PendingQueuePanel {} }
    Component { id: chipComponent; LockChip { maxWidth: 400 } }
    Component { id: frontComponent; PhoneFront {} }
    Component {
        id: editorComponent
        AutomationRuleEditor {
            width: 700
            settingsPage: Item {
                readonly property bool onMac: false
                function formatTrigger(t) { return t }
                function formatAction(a) { return a }
            }
            devices: settingsLogic.devices
        }
    }

    TestCase {
        name: "Iphone"
        when: windowShown

        // As the core sorts them (features/iphone.rs).
        readonly property var never: ["toggles.dnd", "toggles.ringer", "toggles.flashlight", "toggles.volume",
            "toggles.volumes", "toggles.brightness", "toggles.auto_brightness", "toggles.wifi", "toggles.bluetooth",
            "toggles.location", "notifications.reply", "notifications.sensitive", "messages.backup", "calls.audio_app",
            "calls.audio_test", "mirroring.control", "mirroring.app_windows", "mirroring.app_uninstall",
            "mirroring.app_manage", "mirroring.app_list_all", "mirroring.key_mapping", "mirroring.sound",
            "mirroring.sound_from_phone"]
        readonly property var later: ["camera.continuity", "remote.pc_files", "mirroring.view", "mirroring.view_from_phone",
            "mirroring.audio",
            "camera.webcam_screen", "mirror.windows", "mirror.camera", "camera.webcam", "media.phone_mic",
            "media.play_on_phone", "files.storage", "files.browse_phone", "files.recordings", "notifications.mirror",
            "calls.alerts", "calls.control", "media.phone_control", "messages.sms", "calls.log", "calls.dial", "calls.audio"]
        readonly property var works: ["files.send", "clipboard.pc_to_phone", "device.find_phone", "device.battery",
            "device.links_to_phone", "media.pc_control", "files.recent_photos", "contacts.read", "contacts.backup",
            "device.unlock", "device.unlock_from_phone"]
        // An app from before it shared photos and contacts.
        readonly property var older: ({
            "iphone:files.recent_photos": { state: "unsupported", reason: "iphoneLater" },
            "iphone:contacts.read": { state: "unsupported", reason: "iphoneLater" }
        })

        function states(changes) {
            const out = {}
            for (const id of never) out["iphone:" + id] = { state: "unsupported", reason: "iphone", feature: id }
            for (const id of later) out["iphone:" + id] = { state: "unsupported", reason: "iphoneLater", feature: id }
            for (const id of works) out["iphone:" + id] = { state: "available", feature: id }
            out["iphone:clipboard.auto_phone_to_pc"] = { state: "partial", limit: "clipboard.limit.manual" }
            return Object.assign(out, changes || {})
        }
        function setStates(changes) {
            AppController.featureStates = states(changes)
            AppController.capsRevision += 1
        }
        function row(changes) {
            return Object.assign({
                deviceId: "iphone", name: "Anna's iPhone", rawName: "Anna's iPhone", hasNickname: false,
                kind: "phone", os: "ios", osVersion: "26.2", model: "iPhone17,1", online: true, asleep: false, sleeps: true,
                path: "lan", rttMs: 12, battery: 80, charging: false, batteryPlugged: "", batteryFullIn: -1,
                batteryUnplugAt: 0, batteryPlugInAt: 0, cellBars: -1, cellType: "", wifiBars: 3, power: "n/a",
                lastSeen: 1700000000, pairedAt: 0, accent: "", screen: "", reconnect: true, proximity: "",
                proximityReason: "", removedByPeer: false, notifyHeldAway: false, awayNotify: true,
                awayControl: false, proximityLevel: "room", proximityRssi: -999
            }, changes || {})
        }
        function add(changes) {
            DeviceList.append(row(changes))
            DeviceList.revision += 1
            wait(0)
        }
        function sleep() {
            DeviceList.setProperty(0, "online", false)
            DeviceList.setProperty(0, "path", "offline")
            DeviceList.setProperty(0, "asleep", true)
            DeviceList.revision += 1
        }

        function make(component) {
            const item = createTemporaryObject(component, root)
            verify(item)
            waitForRendering(item, 300)
            return item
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
        function texts(item, into) {
            const out = into || []
            if (!item || !item.visible) return out
            if (typeof item.text === "string" && item.text.length > 0) out.push(item.text)
            const kids = item.children || []
            for (let i = 0; i < kids.length; i++) texts(kids[i], out)
            return out
        }
        // Nothing in sight speaks of Android's ways.
        function noAndroid(item) {
            for (const text of texts(item))
                verify(!/Android|Elevated|Assist|Notification access|Update app|Wireless debugging/i.test(text), text)
        }
        function cards(item, into) {
            const out = into || {}
            if (typeof item.cardId === "string" && item.controller !== undefined && typeof item.shown === "boolean")
                out[item.cardId] = item
            for (let i = 0; i < item.children.length; i++) cards(item.children[i], out)
            return out
        }

        function init() {
            IphoneBluetooth.reset()
            DeviceList.clear()
            DeviceList.revision += 1
            TransferList.clear()
            TransferList.sendQueue = "[]"
            NotificationList.reset()
            Preferences.resetHomeStub()
            Preferences.iphonePhotosAsJpeg = false
            AppController.asks = []
            AppController.currentDevice = 0
            AppController.peerPermissionsFor = { iphone: { power: "", permissions: [], allows: ["clipboard"], canAsk: true } }
            AppController.deviceTogglesFor = { iphone: [{ name: "notifications", on: true }, { name: "toggles", on: true },
                                                         { name: "media", on: true }, { name: "clipboard", on: true }] }
            Photos.clear()
            Photos.status = "ready"
            Photos.limited = false
            Photos.saving = false
            Photos.downloadProgress = "{}"
            Photos.savedAsJpeg = []
            Photos.waitingSavesCancelled = 0
            PhoneFiles.section = "photos"
            Messages.status = "unsupported"
            setStates()
        }
        function cleanup() {
            DeviceList.clear()
            DeviceList.revision += 1
            Preferences.resetHomeStub()
            AppController.featureStates = ({})
            AppController.capsRevision += 1
            AppController.peerPermissionsFor = ({})
            Photos.clear()
            Photos.status = "ready"
            Photos.limited = false
            Photos.downloadProgress = "{}"
            Messages.status = "idle"
        }

        function test_the_chip_says_iphone() {
            const chip = make(chipComponent)
            chip.feature = { state: "unsupported", reason: "iphone", feature: "mirroring.control" }
            compare(chip.label, "Not on iPhone")
            compare(chip.helpText, "iPhone doesn't allow this. No app there may tap or type for you.")
            chip.feature = { state: "unsupported", reason: "iphoneLater", feature: "camera.webcam" }
            compare(chip.label, "Not on iPhone yet")
            compare(chip.helpText, "Not on iPhone yet.")
        }

        function test_every_never_has_its_reason() {
            for (const id of never)
                verify(Iphone.why(id).length > 0, id)
        }

        function test_home_has_only_what_an_iphone_does() {
            add()
            const page = make(homeComponent)
            const all = cards(page)
            for (const id of ["device", "quickActions", "chat"])
                verify(all[id].visible, id)
            const controller = all.device.controller
            for (const id of ["phoneControls", "typeOnPhone", "notifications", "call"]) {
                verify(!all[id].visible, id)
                verify(controller.folded(id), id + " isn't offered in Add cards either")
            }
            const shown = texts(page)
            for (const text of ["Send files", "Send clipboard", "iOS 26.2"])
                verify(shown.indexOf(text) >= 0, text)
            for (const text of ["Mirror screen", "Take photo", "Phone as webcam", "Open an app"])
                verify(shown.indexOf(text) < 0, text)
            noAndroid(page)

            compare(controller.menuEntries("typeOnPhone").length, 0)
            // Once the iPhone app does one, it's back where it was.
            setStates({ "iphone:notifications.mirror": { state: "available" } })
            verify(all.notifications.visible)
        }

        function test_an_android_phone_keeps_its_home() {
            add({ os: "android", osVersion: "16", model: "Pixel 9" })
            AppController.featureStates = ({})
            AppController.capsRevision += 1
            const page = make(homeComponent)
            const all = cards(page)
            for (const id of ["typeOnPhone", "notifications"])
                verify(all[id].visible, id)
            verify(!all.device.controller.folded("phoneControls"))
            verify(texts(page).indexOf("Android 16") >= 0)
        }

        function test_asleep_is_no_fault() {
            add()
            const page = make(homeComponent)
            sleep()
            const chip = find(page, "linkChip")
            compare(chip.text, "Asleep")
            const note = find(page, "removedNote")
            verify(note.visible)
            compare(note.text, "Connects when you open NectarLink on your iPhone.")
            verify(!find(page, "deviceOfflineActions").visible, "nothing to fix")
            verify(texts(page).indexOf("Troubleshoot") < 0)

            // Half a day later it's plain offline, as any phone.
            DeviceList.setProperty(0, "asleep", false)
            DeviceList.revision += 1
            verify(chip.text.startsWith("Offline"), chip.text)
            verify(!note.visible)
            verify(find(page, "deviceOfflineActions").visible)
        }

        // One with its doorbell set up is woken from Home, also when it has been
        // away for a day.
        function test_it_is_woken_from_home() {
            add()
            const page = make(homeComponent)
            sleep()
            verify(!find(page, "deviceAsleepActions").visible)
            IphoneBluetooth.doorbells = { iphone: { set: true, status: "away", waking: false } }
            IphoneBluetooth.revision++
            verify(find(page, "deviceAsleepActions").visible)
            compare(find(page, "removedNote").text, "Connects when you open NectarLink on your iPhone.")
            IphoneBluetooth.doorbells = { iphone: { set: true, status: "near", waking: false } }
            IphoneBluetooth.revision++
            compare(find(page, "removedNote").text, "Wakes when you send it something.")
            find(page, "wakeButton").clicked()
            find(page, "wakeRingButton").clicked()
            compare(IphoneBluetooth.calls, ["wake:iphone:false", "wake:iphone:true"])
            IphoneBluetooth.doorbells = { iphone: { set: true, status: "near", waking: true } }
            IphoneBluetooth.revision++
            verify(find(page, "wakeButton").busy && !find(page, "wakeRingButton").enabled)

            DeviceList.setProperty(0, "asleep", false)
            DeviceList.revision += 1
            verify(find(page, "deviceAsleepActions").visible && find(page, "deviceOfflineActions").visible)
            DeviceList.setProperty(0, "reconnect", false)
            DeviceList.revision += 1
            verify(!find(page, "deviceAsleepActions").visible, "told to stay away")
        }

        function test_disconnected_here_isnt_asleep() {
            add({ online: false, asleep: true, reconnect: false, path: "offline" })
            const page = make(homeComponent)
            compare(find(page, "linkChip").text, "Not reconnecting")
            verify(find(page, "deviceOfflineActions").visible)
        }

        function test_the_rail_leaves_out_empty_pages() {
            add()
            // It has photos, and contacts on the Calls page.
            compare(Iphone.emptyPages("iphone").sort(), ["apps", "messages", "notifications"])
            // Not allowed on the iPhone yet: the page stays, to say so.
            setStates({ "iphone:files.recent_photos": { state: "locked", action: "grantPermission", target: "photos" } })
            verify(Iphone.emptyPages("iphone").indexOf("photos") < 0)
            setStates(older)
            compare(Iphone.emptyPages("iphone").sort(), ["apps", "calls", "messages", "notifications", "photos"])
            // Another phone has notifications, so the page stays.
            add({ deviceId: "pixel", os: "android", name: "Pixel" })
            setStates()
            verify(Iphone.emptyPages("iphone").indexOf("notifications") < 0)
            compare(Iphone.emptyPages("pixel"), [])
        }

        function test_calls_has_an_iphones_contacts_alone() {
            add()
            PhoneCall.contacts = JSON.stringify([{ name: "Alice", numbers: [{ number: "+15550101", label: "Mobile" }], starred: false }])
            PhoneCall.logStatus = "unsupported"
            const page = make(callsComponent)
            verify(find(page, "contactsOnly").visible)
            verify(!find(page, "dialer").visible, "nothing here can dial")
            verify(texts(page).indexOf("Alice") >= 0)
            verify(texts(page).indexOf("Recent") < 0)
            noAndroid(page)
            setStates(older)
            verify(texts(page).indexOf("Not on iPhone yet") >= 0)
            PhoneCall.contacts = "[]"
            PhoneCall.logStatus = "ready"
        }

        // With a PC that can have them over Bluetooth, the pages say how.
        function test_texts_and_calls_come_over_bluetooth() {
            add()
            const toSetUp = { state: "locked", action: "setUpBluetooth", target: "" }
            setStates({ "iphone:messages.sms": toSetUp, "iphone:calls.log": toSetUp })
            verify(Iphone.emptyPages("iphone").indexOf("messages") < 0, "it stays in the rail")
            const messages = make(messagesComponent)
            verify(texts(messages).indexOf("Your iPhone's texts, here too") >= 0)
            verify(texts(messages).indexOf("Set up Bluetooth") >= 0)
            PhoneCall.contacts = JSON.stringify([{ name: "Alice", numbers: [{ number: "+15550101", label: "Mobile" }], starred: false }])
            const calls = make(callsComponent)
            verify(find(calls, "contactsOnly").visible && find(calls, "callsBluetooth").visible)
            verify(!find(calls, "dialer").visible)
            // Set up: its calls are here, and still nothing here can dial.
            setStates({ "iphone:messages.sms": { state: "partial", limit: "messages.limit.bluetooth" },
                        "iphone:calls.log": { state: "partial", limit: "calls.limit.recent_bluetooth" } })
            verify(!messages.needsBluetooth && messages.noPictures)
            verify(!find(calls, "contactsOnly").visible && !find(calls, "callsBluetooth").visible)
            verify(!find(calls, "dialer").visible)
            // Calls go through this PC: now it dials.
            setStates({ "iphone:calls.log": { state: "partial", limit: "calls.limit.recent_bluetooth" },
                        "iphone:calls.dial": { state: "partial", limit: "calls.limit.hands_free" } })
            verify(find(calls, "dialer").visible)
            PhoneCall.contacts = "[]"
        }

        function test_pages_say_not_on_iphone_yet() {
            add()
            setStates(older)
            const messages = make(messagesComponent)
            verify(texts(messages).indexOf("Not on iPhone yet") >= 0)
            noAndroid(messages)
            verify(texts(messages).every(t => t.indexOf("Allow") < 0), "nothing to allow")
            const notifications = make(notificationsComponent)
            verify(texts(notifications).indexOf("Not on iPhone yet") >= 0)
            noAndroid(notifications)
            const photos = make(photosComponent)
            verify(texts(photos).indexOf("Not on iPhone yet") >= 0)
            noAndroid(photos)
            const apps = make(appsComponent)
            verify(texts(apps).indexOf("iPhone doesn't allow this. No app there may open or manage other apps.") >= 0)
            noAndroid(apps)
        }

        function test_settings_say_why_and_offer_no_switch() {
            add()
            tryVerify(() => settingsLogic.devices.length === 1)
            compare(settingsLogic.devices[0].role, "phone")
            const section = make(cardsComponent)
            const controls = find(section, "row:toggles")
            compare(controls.reason, "iPhone doesn't allow this. Only you can change these settings, on the iPhone.")
            verify(controls.reasonMuted)
            verify(!find(section, "toggle:toggles").visible)
            compare(find(section, "row:notifications").reason, "Not on iPhone yet.")
            // The switch an iPhone has a use for: this PC's media.
            compare(find(section, "row:media").reason, "")
            verify(find(section, "toggle:media").visible)
            // The one tap form, without a word on what would make it automatic.
            compare(find(section, "row:clipboard").reason, "Copies on Anna's iPhone come over when you share them.")
            verify(find(section, "toggle:clipboard").visible)
            noAndroid(section)
        }

        function test_permissions_are_an_iphones_own() {
            add()
            tryVerify(() => settingsLogic.devices.length === 1)
            const section = make(permissionsComponent)
            compare(find(section, "ask:power") === null || !find(section, "ask:power").visible, true)
            for (const key of ["clipboard_receive", "unlock"])
                verify(find(section, "off:" + key), key)
            for (const key of ["storage", "mic"])
                compare(find(section, "off:" + key), null, key)
            noAndroid(section)
        }

        function test_a_rule_says_it_doesnt_run_for_an_iphone() {
            add()
            tryVerify(() => settingsLogic.devices.length === 1)
            const editor = make(editorComponent)
            const words = "An iPhone disconnects whenever NectarLink isn't open on it, so this rule doesn't run for it."
            compare(editor.sleepNote("phone_disconnected", ""), words)
            compare(editor.sleepNote("phone_connected", "iphone"), words)
            compare(editor.sleepNote("phone_connected", "pixel"), "")
            compare(editor.sleepNote("phone_moved_away", ""), "")
            editor.start()
            tryVerify(() => find(editor, "automationRuleAsleep").visible)
            editor.trigger = "call_ringing"
            tryVerify(() => !find(editor, "automationRuleAsleep").visible)
        }

        function test_what_waits_says_until_when() {
            const panel = make(queueComponent)
            const item = (kind, changes) => Object.assign({ status: "waiting", itemKind: kind, sleeps: true, createdAt: 1 }, changes || {})
            compare(panel.itemSubtitle(item("files")), "Sends when you open NectarLink on it. Kept for two weeks.")
            compare(panel.itemSubtitle(item("link")), "Sends when you open NectarLink on it. Kept for two weeks.")
            compare(panel.itemSubtitle(item("clipboard")), "Sends when you open NectarLink on it. Kept for a day.")
            compare(panel.itemSubtitle(item("task_notify")), "Sends when you open NectarLink on it.")
            verify(panel.itemSubtitle(item("files", { sleeps: false })).startsWith("Queued"))
            compare(panel.itemSubtitle(item("files", { status: "sending" })), "Sending…")
        }

        function test_the_picture_has_an_iphones_front() {
            const island = Iphone.screen(null, "iPhone17,1", "phone")
            fuzzyCompare(island.aspect, 0.461, 0.001)
            verify(island.cutouts[0].y > 0, "the Dynamic Island hangs free")
            compare(Iphone.screen(null, "iPhone14,5", "phone").cutouts[0].y, 0, "a notch doesn't")
            const measured = { aspect: 0.46, corners: { tl: 0.1, tr: 0.1, br: 0.1, bl: 0.1 }, cutouts: [{ x: 0.4, y: 0.1, w: 0.2, h: 0.05 }] }
            compare(JSON.stringify(Iphone.screen(measured, "", "phone")), JSON.stringify(measured), "what it says wins")
            verify(!Iphone.screen({ aspect: 0.5625 }, "iPhone14,6", "phone").cutouts, "an SE has a Home button")
            compare(Iphone.screen(null, "iPad16,3", "tablet"), null)
            const front = make(frontComponent)
            front.screenData = island
            verify(front.art.cutoutSvg.length > 0)
        }

        // ---- Photos ----

        function photosReady() {
            add()
            return make(photosComponent)
        }

        function test_chosen_photos_say_so_and_more_can_be_chosen() {
            const page = photosReady()
            Photos.fill(3)
            const note = find(page, "photosNote")
            verify(!note.visible)
            Photos.limited = true
            verify(note.visible)
            compare(find(page, "photosNoteText").text, "Anna's iPhone shares only the photos you chose.")
            tryVerify(() => find(page, "photosAskMore").width > 0)
            mouseClick(find(page, "photosAskMore"))
            compare(AppController.asks, ["iphone|permission:photos"])
            compare(find(page, "photosNoteText").text, "Sent. Choose more photos on Anna's iPhone.")
            verify(!find(page, "photosAskMore").visible)
        }

        function test_photos_seen_before_stay_while_its_asleep() {
            const page = photosReady()
            Photos.fill(3)
            Photos.limited = true
            sleep()
            Photos.status = "offline"
            verify(find(page, "photosGrid").visible)
            compare(find(page, "photosNoteText").text, "Anna's iPhone is asleep. Open NectarLink on it to load more.")
            verify(!page.canTransfer)
        }

        function test_nothing_seen_yet_says_how_to_see_them() {
            const page = photosReady()
            sleep()
            Photos.status = "offline"
            const shown = texts(page)
            verify(shown.indexOf("Anna's iPhone is asleep") >= 0)
            verify(shown.indexOf("Open NectarLink on it to see its photos here.") >= 0)
            verify(shown.indexOf("Reconnect") < 0)
        }

        function test_a_slow_answer_says_to_keep_the_app_open() {
            const page = photosReady()
            page.slowAfterMs = 50
            Photos.status = "loading"
            const slow = find(page, "photosSlow")
            verify(!slow.visible)
            tryVerify(() => slow.visible)
            compare(slow.text, "Still loading. Keep NectarLink open on Anna's iPhone.")
            Photos.fill(2)
            Photos.status = "ready"
            verify(!slow.visible)
        }

        function test_a_save_waits_and_can_be_stopped() {
            const page = photosReady()
            Photos.fill(3)
            Photos.saving = true
            Photos.downloadProgress = JSON.stringify({ device: "iphone", id: "", folder: "Downloads", batch: 2, batches: 2,
                completed: 200, total: 300, moving: false, waiting: true, queued: 0, done: false })
            sleep()
            const waiting = find(page, "photoTransferWaiting")
            tryVerify(() => waiting.visible)
            compare(waiting.text, "Open NectarLink on Anna's iPhone to go on.")
            const stop = find(page, "cancelWaitingSave")
            // The card grows to fit its new row first; a click before that misses.
            const card = find(page, "photoTransferCard")
            waitForRendering(card, 500)
            tryVerify(() => stop.width > 0 && stop.mapToItem(card, 0, stop.height).y <= card.height)
            mouseClick(stop)
            compare(Photos.waitingSavesCancelled, 1)
        }

        function test_heic_can_be_saved_as_jpeg() {
            const page = photosReady()
            Photos.fill(2)
            Photos.setProperty(1, "name", "IMG_1.HEIC")
            verify(!page.hasHeic(["p0"]))
            verify(page.hasHeic(["p0", "p1"]))
            page.menuIds = ["p1"]
            page.photoMenuChosen("saveJpeg")
            compare(Photos.savedAsJpeg, [["p1"]])
        }
    }
}
