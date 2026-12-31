// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Settings in motion: rows that come with a switch make room for themselves,
// lists keep the rows that stay, a search doesn't throw its results about at
// each letter, and at rest there's nothing of it, in any section.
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
        name: "SettingsMotion"
        when: windowShown

        function addPhone(id, name) {
            DeviceList.append({
                deviceId: id, name: name, rawName: name, hasNickname: false,
                kind: "phone", os: "android", osVersion: "15", model: name, online: true,
                path: "lan", rttMs: 12, battery: 80, charging: false, batteryPlugged: "",
                batteryFullIn: -1, cellBars: -1, cellType: "", wifiBars: 3, power: "assist",
                lastSeen: 0, pairedAt: 0, accent: "", screen: "", reconnect: true,
                proximity: "", proximityReason: "", removedByPeer: false, notifyHeldAway: false, awayNotify: true,
                awayControl: true, proximityLevel: "room", proximityRssi: -999
            })
            DeviceList.revision += 1
        }
        function init() {
            DeviceList.clear()
            DeviceList.revision += 1
            Preferences.settingsLayout = "sidebar"
            Preferences.batteryAlerts = false
            NotificationList.apps = "[]"
            Appearance.reduceMotion = false
        }
        function cleanup() {
            Appearance.reduceMotion = true
            Preferences.settingsLayout = "sidebar"
            Preferences.batteryAlerts = true
            NotificationList.apps = "[]"
            DeviceList.clear()
            DeviceList.revision += 1
        }
        function open(section) {
            const page = createTemporaryObject(pageComponent, root)
            verify(page)
            page.showSection(section)
            // Past what's only just been made or shown.
            wait(150)
            // The section's own turn too, which is no row's.
            tryVerify(() => {
                let turning = false
                each(page, (i) => { if (i instanceof Glide && i.moving) turning = true })
                return !turning && glidesIn(page) === 0
            }, 2000, "nothing moves to begin with")
            return page
        }
        function each(item, does) {
            does(item)
            for (let i = 0; i < item.children.length; i++)
                each(item.children[i], does)
        }
        // How many rows and cards are on their way.
        function glidesIn(page) {
            let n = 0
            each(page, (i) => { if (i instanceof Glides) n += i._now.size })
            return n
        }
        function rowCalled(page, title) {
            let found = null
            each(page, (i) => { if (!found && i.title === title && i.description !== undefined) found = i })
            verify(found, title)
            return found
        }
        function drawn(item) { return item.mapToItem(root, 0, 0).y }
        // Has everything in its new place now rather than with the next frame,
        // which can be late: from the inside out, a row's height is its card's.
        function lay(page) {
            for (let deep = 0; deep < 4; deep++)
                each(page, (i) => { if (i instanceof Column) i.forceLayout() })
        }
        // Nothing moves that's out of the window.
        function scrollTo(page, item) {
            const flick = findChild(page, "settingsContent")
            flick.contentY = Math.max(0, Math.min(flick.contentHeight - flick.height, item.mapToItem(flick.contentItem, 0, 0).y - 300))
        }

        function test_rows_that_come_with_a_switch_push_the_next_card_down() {
            const page = open("notifications")
            const low = rowCalled(page, "Low battery at"), below = rowCalled(page, "Disconnect alerts")
            verify(!low.visible)
            scrollTo(page, below)
            const from = drawn(below)
            Preferences.batteryAlerts = true
            verify(low.visible, "there at once")
            lay(page)
            verify(glidesIn(page) > 0)
            const onItsWay = drawn(below)
            tryVerify(() => glidesIn(page) === 0, 2000)
            const to = drawn(below)
            verify(to > from + 100, "it made room")
            verify(onItsWay < to - 5, "and the card below was on its way: " + from + " " + onItsWay + " " + to)
            // Turned off in the middle, it goes back from where it is.
            Preferences.batteryAlerts = false
            tryVerify(() => drawn(below) < to - 10, 1000)
            Preferences.batteryAlerts = true
            tryVerify(() => glidesIn(page) === 0, 2000)
            compare(drawn(below), to)
        }

        // The view goes back with its end: what's above isn't suddenly lower.
        function test_a_row_that_goes_at_the_very_end_leaves_whats_above_where_it_was() {
            const rule = n => ({ id: "s" + n, phoneFolder: "Folder " + n, pcFolder: "C:/" + n, mode: "two_way", enabled: true })
            Preferences.folderSyncRulesJson = JSON.stringify([1, 2, 3].map(rule))
            const page = open("files")
            const flick = findChild(page, "settingsContent")
            flick.contentY = flick.contentHeight - flick.height
            verify(flick.contentY > 60)
            wait(150)
            const above = rowCalled(page, "Synced folders")
            const from = drawn(above)
            Preferences.folderSyncRulesJson = JSON.stringify([1, 3].map(rule))
            lay(page)
            verify(Math.abs(drawn(above) - from) < 25, "from " + from + " it's at " + drawn(above))
            tryVerify(() => glidesIn(page) === 0 && drawn(above) > from + 30, 2000)
            wait(500)
            const still = drawn(above)
            wait(60)
            compare(drawn(above), still)
            Preferences.folderSyncRulesJson = "[]"
        }

        function test_reduced_motion_puts_them_there_at_once() {
            const page = open("notifications")
            Appearance.reduceMotion = true
            const low = rowCalled(page, "Low battery at"), below = rowCalled(page, "Disconnect alerts")
            scrollTo(page, below)
            const from = drawn(below)
            Preferences.batteryAlerts = true
            waitForPolish(root.Window.window)
            verify(drawn(below) > from + 100, "all the way")
            const at = drawn(below)
            wait(60)
            compare(drawn(below), at)
        }

        function test_a_device_that_goes_leaves_the_others_cards() {
            addPhone("phone-1", "Pixel 9")
            addPhone("phone-2", "Tablet")
            const page = open("devices")
            const cards = () => {
                const out = []
                each(page.sectionItem("devices"), (i) => { if (i.awayControl !== undefined && i.deviceId !== undefined) out.push(i) })
                return out
            }
            compare(cards().map(c => c.deviceId), ["phone-1", "phone-2"])
            const second = cards()[1]
            DeviceList.remove(0)
            DeviceList.revision += 1
            tryVerify(() => cards().length === 1, 1000)
            verify(cards()[0] === second, "the same card, not a new one")
            compare(second.name, "Tablet")
        }

        function test_an_apps_new_rule_keeps_the_rows() {
            const app = (name, rule) => ({ app: "app." + name, name: name, icon: "", rule: rule, onPc: false })
            NotificationList.apps = JSON.stringify([app("Mail", "all"), app("Chat", "all"), app("News", "all")])
            const page = open("notifications")
            const rows = () => {
                const out = []
                each(page.sectionItem("notifications"), (i) => { if (i instanceof NotificationAppRow) out.push(i) })
                return out
            }
            const before = rows()
            compare(before.map(r => r.name), ["Mail", "Chat", "News"])
            NotificationList.apps = JSON.stringify([app("Mail", "all"), app("Chat", "off"), app("News", "all")])
            verify(rows().every((r, i) => r === before[i]))
            compare(before[1].rule, "off")
            NotificationList.apps = JSON.stringify([app("Mail", "all"), app("News", "all")])
            tryVerify(() => rows().length === 2, 1000)
            verify(rows()[1] === before[2])
        }

        function test_search_results_come_once_and_not_at_each_letter_data() {
            return [{ tag: "sidebar" }, { tag: "one_page" }]
        }
        function test_search_results_come_once_and_not_at_each_letter(data) {
            Preferences.settingsLayout = data.tag
            const page = open("general")
            page.searchQuery = "a"
            let card = null
            each(page, (i) => { if (i.visible && i.grows === false && i.padding !== undefined) card = i })
            verify(card !== null)
            verify(card.opacity < 1, "they come in")
            tryVerify(() => card.opacity === 1 && !card.layer.enabled, 2000)
            compare(glidesIn(page), 0)
            for (const typed of ["ap", "app"]) {
                page.searchQuery = typed
                wait(30)
                compare(card.opacity, 1)
                compare(glidesIn(page), 0, "nothing flies at " + typed)
            }
            page.searchQuery = ""
            tryVerify(() => !card.visible && glidesIn(page) === 0, 2000)
        }

        // What 70 cards of this cost while nothing changes.
        function test_no_section_has_anything_of_it_at_rest() {
            addPhone("phone-1", "Pixel 9")
            const page = open("devices")
            page.loadAllSections()
            tryVerify(() => glidesIn(page) === 0, 2000)
            let glides = 0, made = 0, pictures = 0
            each(page, (i) => {
                if (i instanceof Glides) glides++
                if (i instanceof Glide) made++
                if (i.layer.enabled && i instanceof ListRow) pictures++
            })
            verify(glides > 40, "in " + glides + " columns")
            compare(pictures, 0)
            verify(made <= 2, "the page's own two only: " + made)
        }
    }
}
