// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// How Home and what's around it move: where each starts and ends, a change in
// the middle, fades only with reduced motion, and nothing left at rest. The
// pieces they move with have tests of their own (tst_motionpieces).
Item {
    id: root
    width: 200
    height: 200

    NativeWindow { id: fake }
    // As the main window says it (Glide, HeightEdge).
    Window {
        id: win
        property bool placing: false
        width: 1100
        height: 900

        RailNavList {
            id: nav
            y: 60
            spacing: 4
            currentPage: "messages"
        }
        MainTopBar {
            id: bar
            window: fake
            width: 1100
            order: ["home", "notifications", "messages", "settings"]
        }
        Component {
            id: homePage
            HomePage {
                x: 100
                y: 60
                width: 980
                height: 800
                externalDeviceBar: true
            }
        }
        IconButton { id: button; x: 1000; y: 8; iconPath: Icons.refresh }
        PendingQueuePanel { id: pending; anchorItem: button }
        Loader {
            id: palette
            anchors.fill: parent
            active: false
            sourceComponent: CommandPalette {}
        }
        Column {
            width: 400
            Glides { id: rowGlides }
            TransferItem {
                id: transfer
                width: 400
                transferId: "t"
                deviceName: "Pixel 9"
                incoming: true
                recording: false
                title: "holiday.mp4"
                total: 100
                done: 50
                progress: 0.5
                rate: 0
                status: "paused"
                reason: ""
                savedPath: ""
            }
        }
        Badge { id: badge }
    }

    TestCase {
        name: "HomeMotion"
        when: windowShown

        property Item page: null

        function addDevice(id, name) {
            DeviceList.append({
                deviceId: id, name: name, rawName: name, hasNickname: false,
                kind: "phone", os: "android", osVersion: "15", model: name, online: true,
                path: "lan", rttMs: 12, battery: 80, charging: false, batteryPlugged: "",
                batteryFullIn: -1, batteryUnplugAt: 0, batteryPlugInAt: 0, cellBars: -1, cellType: "", wifiBars: 3, power: "assist",
                lastSeen: 0, pairedAt: 0, accent: "", screen: "", reconnect: true,
                proximity: "", proximityReason: "", removedByPeer: false, notifyHeldAway: false, awayNotify: true,
                awayControl: true, proximityLevel: "room", proximityRssi: -999
            })
            DeviceList.revision += 1
        }
        function addTransfer(id) {
            TransferList.insert(0, { transferId: id, deviceName: "Pixel 9", incoming: true, recording: false, title: id + ".jpg",
                total: 100, done: 100, progress: 1, rate: 0, status: "done", reason: "", savedPath: "" })
        }

        function initTestCase() {
            win.show()
            verify(waitForRendering(win.contentItem, 5000))
        }
        function init() {
            Preferences.resetHomeStub()
            const layout = { cards: [{ id: "transfers", size: "m", x: 0, w: 12 }, { id: "device", size: "m", x: 0, w: 12 },
                                     { id: "timeline", size: "l", x: 0, w: 12 }] }
            Preferences.homeLayouts = { a: layout, b: layout }
            Preferences.homeChanged()
            Preferences.resetRailPages()
            TransferList.clear()
            TransferList.sendQueue = "[]"
            Webcam.phase = "off"
            DeviceList.clear()
            addDevice("a", "Pixel 9")
            addDevice("b", "Galaxy")
            AppController.currentDevice = 0
            fake.page = "home"
            AppController.featureStates = ({})
        }
        function cleanup() {
            if (page)
                page.destroy()
            page = null
            palette.active = false
            pending.close()
            Appearance.reduceMotion = true
            wait(20)
        }
        function cleanupTestCase() {
            DeviceList.clear()
            DeviceList.revision += 1
            TransferList.clear()
            Preferences.resetHomeStub()
            Webcam.phase = "streaming"
        }
        function move() {
            // Past what's only just been made or shown.
            wait(130)
            Appearance.reduceMotion = false
        }
        function drawn(item) { return item.mapToItem(win.contentItem, 0, 0) }
        function makeHome() {
            page = homePage.createObject(win.contentItem)
            verify(waitForRendering(page, 5000))
            // The cards glide once the page has settled.
            wait(400)
            move()
        }

        // A call that goes on can't be dismissed with the rest of its group.
        function test_an_ongoing_notification_stays_as_its_group_goes() {
            const layout = { cards: [{ id: "notifications", size: "l", x: 0, w: 12 }] }
            Preferences.homeLayouts = { a: layout, b: layout }
            Preferences.homeChanged()
            NotificationList.count = 3
            NotificationList.visibleCount = 1
            makeHome()
            const list = findChild(page, "homeNotifications")
            list.model.append({ deviceId: "a", deviceName: "Pixel 9", key: "calls", app: "app.calls", appName: "Calls",
                title: "Call with Anna", text: "Since 5 minutes", sub: "", when: Date.now(), iconUrl: "", imageId: "",
                actions: "[]", replyAction: "", replyLabel: "", replies: "[]", otpCode: "", live: "", ongoing: true,
                groupCount: 3, groupIndex: 0, groupExpanded: false, groupSummary: "" })
            tryVerify(() => list.itemAt(0) !== null, 1000)
            const row = list.itemAt(0)
            verify(row.canDismiss)
            row.dismissSelf()
            tryVerify(() => NotificationList.dismissGroupCalls.length === 1, 1000)
            list.model.setProperty(0, "groupCount", 1)
            for (let i = 0; i < 10; i++) {
                verify(row.visible, "it never goes")
                wait(30)
            }
            NotificationList.reset()
        }

        // ---- What's around Home ----
        function test_the_palette_is_over_at_once_and_goes_once_it_has_faded() {
            move()
            palette.active = true
            const item = palette.item
            tryVerify(() => item.shown && item.topmost, 2000)
            tryVerify(() => findChild(item, "commandPaletteCard").parent !== null && item.shown)
            wait(300)
            item.close()
            verify(!item.topmost && !item.modalActive, "the keyboard is the page's again")
            tryVerify(() => !item.shown, 1000)
        }

        // ---- The side bar ----
        function test_a_page_moved_in_the_side_bar_goes_there_with_its_mark() {
            move()
            const messages = nav.itemForPage("messages"), calls = nav.itemForPage("calls")
            const mark = findChild(nav, "navMarker")
            const from = messages.y
            nav.movePageToVisible("messages", 3)
            compare(nav.itemForPage("messages"), messages, "the same item")
            compare(nav.itemForPage("calls"), calls)
            verify(Math.abs(messages.y - from) < nav.pitch, "from where it was")
            tryVerify(() => messages.y > from + 5 && messages.layer.enabled, 1000)
            fuzzyCompare(mark.y, messages.y + messages.markAt.y, 0.01, "its mark goes along")
            // Back, in the middle of it.
            const at = messages.y
            nav.movePageToVisible("messages", 1)
            verify(Math.abs(messages.y - at) < 12, "no jump")
            tryVerify(() => messages.y === 2 * nav.pitch && calls.y === 3 * nav.pitch, 3000)
            verify(!messages.layer.enabled && !calls.layer.enabled)
        }
        function test_the_side_bar_is_there_at_once_when_the_window_changes() {
            move()
            nav.spacing = 6
            const settings = nav.itemForPage("settings")
            compare(settings.y, (nav.itemCount - 1) * nav.pitch)
            nav.spacing = 4
            compare(settings.y, (nav.itemCount - 1) * nav.pitch)
            Appearance.reduceMotion = true
            nav.movePageToVisible("messages", 3)
            compare(nav.itemForPage("messages").y, 4 * nav.pitch, "and with reduced motion")
        }
        function test_a_hidden_page_leaves_and_comes_back_in_its_place() {
            move()
            const settings = nav.itemForPage("settings")
            nav.hiddenPages = ["photos"]
            tryCompare(settings, "y", (nav.itemCount - 1) * nav.pitch, 2000)
            nav.hiddenPages = []
            const photos = nav.itemForPage("photos")
            compare(photos.y, 4 * nav.pitch, "it's in its place")
            verify(photos.opacity < 1, "and fades in")
            tryVerify(() => photos.opacity === 1 && settings.y === (nav.itemCount - 1) * nav.pitch, 2000)
        }

        // ---- The title bar ----
        function test_another_pages_title_comes_from_its_side_and_the_devices_go_along() {
            move()
            const title = findChild(bar, "pageTitle")
            const devices = bar.children.find(c => c.naturalWidth !== undefined)
            const was = drawn(devices).x
            fake.page = "notifications"
            tryVerify(() => bar.turning, 1000)
            verify(drawn(title).y > bar.height / 2 - title.height / 2, "from below: it's further down in the side bar")
            verify(devices.x > was + 20)
            verify(drawn(devices).x < devices.x - 1, "the devices start from where they were")
            tryVerify(() => !bar.turning && drawn(devices).x === devices.x, 2000)
            verify(!devices.layer.enabled)
            fake.page = "home"
            tryVerify(() => bar.turning, 1000)
            verify(drawn(title).y < bar.height / 2 - title.height / 2, "and from above on the way back")
            tryVerify(() => !bar.turning, 2000)
        }

        // ---- Home ----
        function test_another_device_comes_from_the_side_its_pill_is_on() {
            makeHome()
            const pages = findChild(page, "homeDevicePages")
            const at = drawn(pages).x
            AppController.currentDevice = 1
            tryVerify(() => pages.layer.enabled, 1000)
            verify(drawn(pages).x > at, "the next one, from the right")
            const leaving = findChild(page, "homeLeavingPage")
            verify(leaving.visible && leaving.sourceItem !== null, "the one before is still seen going")
            compare(page.currentDeviceId, "b")
            // Back again before it's there.
            AppController.currentDevice = 0
            compare(page.currentDeviceId, "a", "it's there in the click")
            tryVerify(() => drawn(pages).x < at, 1000, "the one before, from the left")
            tryVerify(() => drawn(pages).x === at && pages.opacity === 1 && !pages.layer.enabled, 2000)
            compare(page.leavingRow, -1, "and its page is let go of")
            verify(!leaving.visible && leaving.sourceItem === null)
        }
        // Files are dropped onto the page itself, for the device on screen.
        function test_files_can_be_dropped_after_going_to_another_device_and_back_data() {
            return [{ tag: "phones", kind: "phone", feature: "files.send" },
                    { tag: "computers", kind: "desktop", feature: "pc.files" }]
        }
        function test_files_can_be_dropped_after_going_to_another_device_and_back(data) {
            const states = {}
            states[data.feature] = { state: "available" }
            AppController.featureStates = states
            DeviceList.setProperty(0, "kind", data.kind)
            DeviceList.setProperty(1, "kind", data.kind)
            makeHome()
            const drop = findChild(page, "homeDrop")
            verify(drop.enabled)
            for (const row of [1, 0, 1, 0]) {
                AppController.currentDevice = row
                compare(page.currentDeviceId, row === 0 ? "a" : "b")
                verify(drop.enabled, "on " + page.currentDeviceId)
                tryCompare(page, "leavingRow", -1, 2000)
                verify(drop.enabled, "and once the page before is gone")
            }
            states["b:" + data.feature] = { state: "unsupported" }
            AppController.featureStates = Object.assign({}, states)
            AppController.currentDevice = 1
            verify(!drop.enabled, "one that takes no files")
            AppController.currentDevice = 0
            verify(drop.enabled)
            DeviceList.clear()
            DeviceList.revision += 1
            verify(!drop.enabled, "nobody to send to")
        }
        function test_a_playing_webcam_is_never_drawn_into_a_picture() {
            Webcam.phase = "streaming"
            makeHome()
            const pages = findChild(page, "homeDevicePages")
            const at = drawn(pages).x
            AppController.currentDevice = 1
            tryCompare(page, "currentDeviceId", "b")
            wait(20)
            verify(!pages.layer.enabled)
            compare(drawn(pages).x, at)
        }
        function frameOf(id) { return page.arrangeGrid.frameOf(id) }
        function test_a_card_that_comes_up_rises_into_its_own_place() {
            makeHome()
            const frame = frameOf("transfers"), device = frameOf("device")
            verify(!frame.visible)
            const was = device.y
            addTransfer("one")
            tryVerify(() => frame.visible && frame.arriving, 1000)
            const place = page.arrangeGrid
            verify(Math.abs(frame.x - place.slots["transfers"].x) < 0.5, "not from the corner")
            verify(frame.y >= place.tops["transfers"] && frame.y <= place.tops["transfers"] + Theme.rowTravel + 1)
            verify(frame.opacity < 1)
            verify(device.y < place.tops["device"] || device.y === was, "the others make room")
            tryVerify(() => frame.y === place.tops["transfers"] && frame.opacity === 1 && !frame.layer.enabled
                            && device.y === place.tops["device"], 3000)
            TransferList.clear()
            tryVerify(() => !frame.visible && device.y === was, 3000)
        }
        function test_with_reduced_motion_a_card_only_fades_in() {
            makeHome()
            Appearance.reduceMotion = true
            addTransfer("one")
            const frame = frameOf("transfers")
            tryVerify(() => frame.visible, 1000)
            compare(frame.y, page.arrangeGrid.tops["transfers"])
            tryCompare(frame, "opacity", 1, 1000)
        }
        function test_arranging_opens_the_cards_and_then_shows_their_edges() {
            makeHome()
            const frame = frameOf("device")
            const body = findChild(frame, "cardBody")
            const at = drawn(body).y
            page.startCustomize()
            tryVerify(() => frame.height > 0 && !frame.opened, 1000)
            compare(frame.fitted, 0, "no outline ahead of the card")
            const first = drawn(body).y
            tryVerify(() => frame.opened && frame.fitted === 1 && !body.layer.enabled, 3000)
            verify(first < drawn(body).y - 20, "what's in it goes down from where it was")
            page.arrange.finishEditing()
            tryVerify(() => frame.fitted === 1 && drawn(body).y === at, 3000)
        }

        // Read again as something else changes, the rows that stay are the same.
        function test_home_s_timeline_keeps_its_rows() {
            const row = (id) => ({ id: id, kind: "clip", title: id, subtitle: "" })
            ClipboardOverlays.timelinePreview = JSON.stringify([row("1"), row("2")])
            makeHome()
            const card = frameOf("timeline")
            const body = findChild(card, "cardBody").children[0]
            const rows = () => Array.from(body.children).filter(c => c.modelData !== undefined && c.modelData !== null)
            const first = rows().find(r => r.modelData.id === "1")
            verify(first)
            ClipboardOverlays.timelinePreview = JSON.stringify([row("0"), row("1")])
            compare(rows().map(r => r.modelData.id).sort(), ["0", "1"])
            compare(rows().find(r => r.modelData.id === "1"), first)
            ClipboardOverlays.timelinePreview = "[]"
        }

        // ---- What waits to be sent ----
        function test_the_pending_list_keeps_its_rows_and_its_edge_follows() {
            const item = (id) => ({ id: id, deviceId: "a", deviceName: "Pixel 9", kind: "files", icon: "file", title: id,
                                    status: "waiting", reason: "", totalBytes: 1, progress: 0, createdAt: 1, live: false })
            TransferList.sendQueue = JSON.stringify([item("x"), item("y"), item("z")])
            move()
            pending.open()
            tryVerify(() => findChild(pending, "pendingCancel_z") !== null, 2000)
            wait(500)
            const card = findChild(pending, "pendingQueueCard")
            const tall = card.height
            const z = findChild(pending, "pendingCancel_z")
            TransferList.sendQueue = JSON.stringify([item("x"), item("z")])
            compare(findChild(pending, "pendingCancel_z"), z, "the same row")
            tryCompare(card, "height", tall - 52, 1000)
            verify(card.children.some(c => c.radius !== undefined && c.height > card.height + 5), "its edge is on its way")
            tryVerify(() => !card.children.some(c => c.radius !== undefined && c.height !== card.height), 2000)
        }

        // ---- A transfer ----
        function test_a_transfers_bar_folds_away_once_its_seen_full() {
            move()
            const tall = transfer.implicitHeight
            transfer.status = "done"
            compare(transfer.implicitHeight, tall, "full for a moment")
            tryCompare(transfer, "implicitHeight", tall - 16, 2000)
            transfer.status = "paused"
            tryCompare(transfer, "implicitHeight", tall, 200, "and back at once")
        }

        function test_a_badge_pops_in_and_says_what_it_said_as_it_goes() {
            move()
            badge.count = 3
            verify(badge.visible || badge.scale === 0)
            tryCompare(badge, "scale", 1, 1000)
            badge.count = 0
            compare(badge.shownCount, 3)
            tryVerify(() => !badge.visible, 1000)
        }
    }
}
