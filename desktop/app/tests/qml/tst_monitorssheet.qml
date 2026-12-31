// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The devices around the monitors (#1807): dragged to a free edge, or picked
// and placed with a click or the keyboard.
Item {
    id: root
    width: 900
    height: 800

    MonitorsSheet {
        id: sheet
        devices: [
            { id: "mac", name: "MacBook Pro", role: "pc", kind: "laptop", online: true },
            { id: "phone", name: "Pixel 9", role: "phone", kind: "phone", online: true },
            { id: "pc", name: "Work PC", role: "pc", kind: "desktop", online: false }
        ]
    }

    TestCase {
        name: "MonitorsSheet"
        when: windowShown

        readonly property string started: JSON.stringify([
            { device: "mac", monitor: "m1", side: "left" }, { device: "phone", monitor: "m2", side: "right" }
        ])
        // As they are at first: some tests change them.
        property var allMonitors: []
        property var allEdges: []

        function initTestCase() {
            allMonitors = Preferences.besideMonitors
            allEdges = Preferences.besideEdges
        }
        function init() {
            Preferences.besideOptions = "{}"
            Preferences.besidePlaces = started
            sheet.show("phone")
            tryCompare(sheet, "entrance", 1)
        }
        function cleanup() {
            sheet.close()
            tryCompare(sheet, "visible", false)
            Preferences.besideMonitors = allMonitors
            Preferences.besideEdges = allEdges
            sheet.onMac = false
            AppController.accessibilityGrantedForTest = true
            Preferences.besidePlaces = "[]"
            Preferences.besideOptions = "{}"
        }
        function part(name) { return findChild(sheet, name) }
        function placeOf(id) {
            const place = JSON.parse(Preferences.besidePlaces).find((p) => p.device === id)
            return place ? place.monitor + " " + place.side : ""
        }
        function overlap(a, b) {
            return Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x) > 1
                && Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y) > 1
        }

        function test_the_monitors_and_every_free_edge_fit_without_covering_each_other() {
            const stage = part("monitorStage")
            const boxes = sheet.layout.monitors.map((m) => sheet.onStage(m))
            const tiles = sheet.spots.map((s) => Qt.rect(s.x, s.y, sheet.tileWidth, sheet.tileHeight))
            compare(tiles.length, 8)
            const all = boxes.concat(tiles)
            for (let i = 0; i < all.length; i++) {
                verify(all[i].x >= -1 && all[i].x + all[i].width <= stage.width + 1, "column of " + i)
                verify(all[i].y >= -1 && all[i].y + all[i].height <= stage.height + 1, "row of " + i)
                for (let j = 0; j < i; j++)
                    verify(!overlap(all[i], all[j]), j + " and " + i)
            }
        }

        function test_a_device_is_dragged_to_another_edge() {
            const tile = part("placed:phone")
            const slot = part("slot:m3:left")
            verify(!slot.visible, "only while one is picked")
            const to = slot.mapToItem(tile, slot.width / 2, slot.height / 2)
            mousePress(tile, 40, 30)
            mouseMove(tile, 50, 40)
            verify(slot.visible)
            mouseMove(tile, to.x, to.y)
            verify(slot.near)
            mouseRelease(tile, to.x, to.y)
            compare(placeOf("phone"), "m3 left")
            compare(placeOf("mac"), "m1 left", "the other one stays")
            verify(!sheet.picking && !slot.visible)
            // Dropped nowhere near an edge, it goes back.
            const again = part("placed:phone")
            tryCompare(again, "x", again.spot.x)
            mousePress(again, 40, 30)
            mouseMove(again, 60, 40)
            const middle = part("monitorStage").mapToItem(again, 330, 230)
            mouseMove(again, middle.x, middle.y)
            verify(sheet.nearSpot === null)
            mouseRelease(again, middle.x, middle.y)
            compare(placeOf("phone"), "m3 left")
        }

        function test_one_without_a_place_is_picked_and_placed_with_the_keyboard() {
            const tile = part("tray:pc")
            verify(tile.visible, "under the monitors")
            tile.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Space)
            verify(sheet.picking)
            compare(part("monitorInfo").description, "Pick an edge.")
            const slot = part("slot:m3:top")
            compare(slot.Accessible.name, "Above monitor 3")
            slot.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Return)
            compare(placeOf("pc"), "m3 top")
            verify(part("placed:pc") !== null)
            tryVerify(() => part("placed:pc").activeFocus, 1000, "the keyboard goes on from there")
            compare(part("monitorInfo").description, "Above monitor 3")
            compare(part("monitorInfo").reason, "Not connected.")
        }

        function test_taken_away_it_has_no_place_and_moving_can_be_called_off() {
            mouseClick(part("besideMove"))
            verify(sheet.picking)
            mouseClick(part("besideMove"))
            verify(!sheet.picking)
            compare(placeOf("phone"), "m2 right")
            mouseClick(part("besideTakeAway"))
            compare(placeOf("phone"), "")
            verify(part("tray:phone") !== null)
            compare(sheet.selected, "")
        }

        function test_where_the_mouse_crosses_is_picked_and_shown() {
            const zone = part("besideZonePosition")
            compare(zone.value, "whole")
            compare(zone.options.map((o) => o.label), ["Whole edge", "Top", "Middle", "Bottom"])
            const calls = Preferences.besidePreviewCalls
            zone.picked("bottom")
            compare(JSON.parse(Preferences.besideOptions).phone.zonePosition, "bottom")
            compare(zone.value, "bottom")
            verify(Preferences.besidePreviewCalls > calls, "on the screen itself too")
            const place = sheet.placeOf("phone")
            const box = sheet.onStage(sheet.monitorOf("m2"))
            const bar = sheet.crossing(place, place.at[0])
            fuzzyCompare(bar.height, box.height / 2, 1)
            fuzzyCompare(bar.y + bar.height, box.y + box.height, 1)
            // From left to right above a monitor.
            Preferences.putBeside("phone", "m3", "top")
            compare(zone.options.map((o) => o.label), ["Whole edge", "Left", "Middle", "Right"])
        }

        function test_a_mac_says_its_new_and_asks_for_the_permission() {
            verify(!part("macIsNew").visible && !part("macMouseNotAllowed").visible)
            sheet.onMac = true
            AppController.accessibilityGrantedForTest = false
            sheet.refresh()
            verify(part("macIsNew").text.indexOf("Control+Option+Esc") >= 0)
            verify(part("macIsNew").visible && part("macMouseNotAllowed").visible)
            const calls = AppController.openAccessibilitySettingsCalls
            part("macMouseAllow").clicked()
            compare(AppController.openAccessibilitySettingsCalls, calls + 1)
            AppController.accessibilityGrantedForTest = true
            tryVerify(() => !part("macMouseNotAllowed").visible, 3000, "gone once it's allowed")
        }

        // The ends of the part that crosses, dragged along the edge (#1807).
        function test_the_part_that_crosses_is_dragged_by_its_ends() {
            const start = part("zoneStart")
            const end = part("zoneEnd")
            verify(start && end)
            compare([sheet.ends.from, sheet.ends.to], [0, 100])
            const calls = Preferences.besidePreviewCalls
            mousePress(end, 7, 7)
            mouseMove(end, 7, 7 - end.length * 0.4)
            compare(sheet.ends.to, 60, "it follows")
            compare(Preferences.besideOptions, "{}", "saved once let go")
            mouseRelease(end, 7, 7)
            const saved = JSON.parse(Preferences.besideOptions).phone
            compare([saved.zonePosition, saved.zoneFrom, saved.zoneTo], ["own", 0, 60])
            verify(Preferences.besidePreviewCalls > calls)
            compare(part("besideZonePosition").value, "own", "none of the four")

            // With the keyboard, and never past the other end.
            start.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Down)
            compare([sheet.ends.from, sheet.ends.to], [5, 60])
            sheet.moveEnd(true, 90)
            sheet.keepEnds()
            compare([sheet.ends.from, sheet.ends.to], [55, 60])
            // One of the four again, and its ends to go on from.
            part("besideZonePosition").picked("bottom")
            compare([sheet.ends.from, sheet.ends.to], [50, 100])
            sheet.moveEnd(true, 0)
            sheet.keepEnds()
            compare(sheet.zone, "whole", "from end to end")
        }

        function test_a_monitor_left_out_offers_no_edges() {
            mouseClick(part("monitor:m3"))
            const row = part("monitorUsed")
            verify(row.visible)
            compare(row.title, "Monitor 3")
            compare(sheet.selected, "")
            const toggle = part("monitorLeaveOut")
            verify(!toggle.checked)
            toggle.toggled(true)
            verify(toggle.checked)
            compare(sheet.spots.filter((s) => s.monitor === "m3").length, 0)
            compare(sheet.spots.length, 5)
            compare(part("monitor:m3").Accessible.description, "Left out")
            toggle.toggled(false)
            compare(sheet.spots.length, 8)
            sheet.pick("phone")
            verify(!row.visible, "a device again")
        }

        // An ultrawide left of a big one, and a narrow one that only touches its corner.
        function test_a_narrow_monitor_at_the_corner_leaves_room_for_every_tile() {
            Preferences.besideMonitors = [
                { id: "m2", name: "", number: 2, main: true, x: 0, y: 0, width: 3840, height: 2160 },
                { id: "m3", name: "", number: 3, main: false, x: -3440, y: 400, width: 3440, height: 1440 },
                { id: "m1", name: "", number: 1, main: false, x: 3840, y: 2160, width: 480, height: 1920 }
            ]
            Preferences.besideEdges = [
                { monitor: "m2", side: "right" }, { monitor: "m2", side: "top" }, { monitor: "m2", side: "bottom" },
                { monitor: "m3", side: "left" }, { monitor: "m3", side: "top" }, { monitor: "m3", side: "bottom" }
            ]
            sheet.refresh()
            Preferences.putBeside("mac", "m3", "left")
            Preferences.putBeside("phone", "m2", "right")
            const boxes = sheet.layout.monitors.map((m) => sheet.onStage(m))
            for (const id of ["mac", "phone"]) {
                const spot = sheet.spotOf(sheet.placeOf(id))
                const tile = Qt.rect(spot.x, spot.y, sheet.tileWidth, sheet.tileHeight)
                for (const box of boxes)
                    verify(!overlap(tile, box), id)
            }
        }

        function test_an_unplugged_monitors_device_waits() {
            Preferences.putBeside("phone", "m3", "right")
            sheet.pick("phone")
            verify(part("placed:phone") !== null)
            Preferences.besideMonitors = allMonitors.filter((m) => m.id !== "m3")
            sheet.refresh()
            verify(part("tray:phone") !== null)
            compare(part("monitorInfo").description, "Waits until its monitor is there, and not left out.")
            compare(placeOf("phone"), "m3 right", "it keeps its place")
        }

        // Asking takes a moment in which nothing here is drawn: not every second.
        function test_a_monitor_that_comes_or_goes_shows_without_asking_all_the_time() {
            const calls = Preferences.besideLayoutCalls
            wait(1300)
            compare(Preferences.besideLayoutCalls, calls)
            Preferences.besideMonitors = allMonitors.filter((m) => m.id !== "m3")
            const now = Preferences.besideLayout()
            Preferences.besideLayoutRead(now)
            compare(sheet.layout.monitors.length, 2)
            sheet.close()
            Preferences.besideMonitors = allMonitors
            Preferences.besideLayoutRead(Preferences.besideLayout())
            compare(sheet.layout.monitors.length, 2, "read anew when it opens")
            sheet.show("phone")
            compare(sheet.layout.monitors.length, 3)
        }

        function test_one_a_shortcut_turned_off_is_turned_on_here() {
            Preferences.besidePlaces = JSON.stringify([{ device: "phone", monitor: "m2", side: "right", off: true }])
            const on = part("besideTurnOn")
            verify(on.visible)
            compare(part("monitorInfo").reason, "Turned off with a shortcut.")
            // The row makes room for it first.
            tryVerify(() => on.x + on.width <= part("besideMove").x)
            mouseClick(on)
            verify(!sheet.placeOf("phone").off)
            verify(!on.visible)
        }
    }
}
