// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink
import "../../qml/pages" as Pages

// Small things in the main window that were cut short, or on the wrong side in
// a right-to-left language.
Item {
    id: root
    width: 1100
    height: 760

    FontLoader { source: "../../../../assets/fonts/Figtree.ttf" }

    Item {
        id: mirrored
        anchors.fill: parent
        LayoutMirroring.enabled: true
        LayoutMirroring.childrenInherit: true
    }

    Component { id: homeComponent; HomePage { width: root.width - 98; height: root.height; active: true } }
    Component { id: appsComponent; AppsPage { anchors.fill: parent; active: true; deviceId: "dev-1"; deviceName: "Pixel 9" } }
    Component { id: callsComponent; Pages.CallsPage { anchors.fill: parent; deviceId: "dev-1"; deviceName: "Pixel 9" } }
    Component { id: messagesComponent; MessagesPage { anchors.fill: parent } }
    Component { id: fieldComponent; Field { width: 200; hint: "Search" } }
    Component { id: areaComponent; FieldArea { width: 200; hint: "Search" } }

    TestCase {
        name: "WindowDetails"
        when: windowShown

        function init() {
            Preferences.resetHomeStub()
            DeviceList.clear()
        }
        function cleanup() {
            Preferences.textSize = 100
            MediaList.clear()
            MediaList.revision += 1
            DeviceList.clear()
            DeviceList.revision += 1
            PhoneCall.callLog = "[]"
            Mirror.reset()
            Messages.thread = ""
            Messages.threads = "[]"
            Messages.currentIsChat = false
        }

        function find(item, accept) {
            if (accept(item))
                return item
            for (const kid of item.children || []) {
                const hit = find(kid, accept)
                if (hit)
                    return hit
            }
            return null
        }
        function named(item, name) { return find(item, (i) => i.objectName === name) }
        function saying(item, text) { return find(item, (i) => i.text === text && i.visible) }
        function home(changes) {
            const row = {
                deviceId: "phone-1", name: "Testphone", rawName: "Testphone", hasNickname: false,
                kind: "phone", os: "android", osVersion: "16", model: "Pixel 9", online: true,
                path: "lan", rttMs: 12, battery: 62, charging: true, batteryPlugged: "",
                batteryFullIn: -1, batteryUnplugAt: 0, batteryPlugInAt: 0, cellBars: -1, cellType: "", wifiBars: 3, power: "assist",
                lastSeen: 0, pairedAt: 0, accent: "", screen: "", reconnect: true,
                proximity: "", proximityReason: "", removedByPeer: false, notifyHeldAway: false, awayNotify: true,
                awayControl: true, proximityLevel: "room", proximityRssi: -999
            }
            DeviceList.append(Object.assign(row, changes || {}))
            DeviceList.revision += 1
            MediaList.append({
                deviceId: "phone-1", playerId: "music", app: "Music", title: "Golden Hour Drive", artist: "Lumen Coast", art: "",
                playing: true, canPlay: true, canPause: true, canNext: true, canPrevious: true,
                canSeek: true, volumeSteps: false, duration: 196000, position: 1000, positionAt: 0
            })
            MediaList.revision += 1
            const page = createTemporaryObject(homeComponent, root)
            wait(60)
            return page
        }

        function test_the_connection_is_never_cut_data() {
            return [
                { tag: "wifi", row: {}, text: "Wi‑Fi · 12 ms" },
                { tag: "wifi slow", row: { rttMs: 114 }, text: "Wi‑Fi" },
                { tag: "usb", row: { path: "usb", rttMs: 114 }, text: "USB · 114 ms" },
                { tag: "bluetooth", row: { path: "bluetooth" }, text: "Bluetooth" },
                { tag: "large text", row: { rttMs: 114 }, size: 125, text: "Wi‑Fi" },
                { tag: "disconnected", row: { online: false, reconnect: false }, text: "" }
            ]
        }
        function test_the_connection_is_never_cut(data) {
            Preferences.textSize = data.size || 100
            const page = home(data.row)
            const chip = named(page, "linkChip")
            const said = saying(chip, chip.text)
            verify(!said.truncated, chip.text + " in " + said.width)
            if (data.text.length > 0)
                compare(chip.text, data.text)
            verify(chip.width <= chip.parent.width)
            if (chip.text !== "Wi‑Fi" && chip.text !== "Bluetooth")
                return
            verify(chip.description.length > chip.text.length, "the rest is still read out")
        }

        function test_larger_text_breaks_no_name_in_two_data() {
            return [{ tag: "narrow", width: 1002 }, { tag: "usual", width: 1024 }, { tag: "wide", width: 1060 }]
        }
        function test_larger_text_breaks_no_name_in_two(data) {
            Preferences.textSize = 125
            const page = home()
            page.width = data.width
            wait(30)
            verify(named(page, "deviceName").twoLines === false)
            const name = named(page, "deviceName")
            compare(name.lineCount, 1)
            verify(!name.truncated)
        }

        // Beside a wide "Phone" the app's name was a lone "…".
        function test_the_players_app_shows_whole_or_not_at_all() {
            const page = home()
            const app = named(page, "playerAppName")
            for (let width = 400; width >= 100; width -= 4) {
                named(page, "playerHeader").width = width
                verify(!app.visible || !app.truncated || app.width >= 48, "at " + width)
            }
        }

        function test_home_scrolls_past_a_question_in_the_corner() {
            const page = home()
            const flick = find(page, (i) => i instanceof Flickable && i.contentHeight > 300)
            const before = flick.contentHeight
            page.bottomRoom = 60
            compare(flick.contentHeight, before + 60)
        }

        function test_empty_boxes_have_the_caret_at_the_hint_data() {
            return [{ tag: "one line", made: fieldComponent }, { tag: "several", made: areaComponent }]
        }
        function test_empty_boxes_have_the_caret_at_the_hint(data) {
            const right = createTemporaryObject(data.made, mirrored)
            verify(right.cursorRectangle.x > 190, "at " + right.cursorRectangle.x)
            right.text = "abc"
            verify(right.positionToRectangle(0).x > 100, "it stays there with what's typed")
            const left = createTemporaryObject(data.made, root)
            verify(left.cursorRectangle.x < 10)
        }

        function test_headings_are_on_the_side_reading_starts() {
            AppController.featureStates = { "dev-1:mirroring.app_windows": { state: "available" } }
            AppController.capsRevision++
            Mirror.apps = JSON.stringify([{ key: "a.b", pkg: "a.b", label: "Chat", icon: "" }])
            Mirror.appsDevice = "dev-1"
            Mirror.appsState = "ready"
            const apps = createTemporaryObject(appsComponent, mirrored)
            const head = named(apps, "appsGrid").headerItem
            const lead = findChild(head, "leadHeading")
            verify(lead)
            compare(lead.width, lead.parent.width)
            compare(lead.effectiveHorizontalAlignment, Text.AlignRight)

            PhoneCall.callLog = JSON.stringify([{ id: "1", number: "+15550100", name: "Ada", direction: "incoming", date: Date.now(), duration: 5 }])
            const calls = createTemporaryObject(callsComponent, mirrored)
            const list = findChild(calls, "recentList")
            tryVerify(() => list.itemAtIndex(0) !== null)
            const day = find(list.itemAtIndex(0), (i) => i.topPadding === 19)
            compare(day.effectiveHorizontalAlignment, Text.AlignRight)
            compare(day.rightPadding, 20)
        }

        // The box is one line high while it's empty; the hint's g and y reach below that.
        function test_the_message_hint_isnt_cut() {
            const page = createTemporaryObject(messagesComponent, root)
            const input = named(page, "composeBodyInput")
            const flick = find(page, (i) => i instanceof Flickable && i.contentItem === input.parent)
            verify(flick)
            verify(!flick.clip)
            input.text = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl"
            tryVerify(() => flick.clip, 1000, "a long text is cut where the box ends")
            input.text = ""
        }
    }
}
