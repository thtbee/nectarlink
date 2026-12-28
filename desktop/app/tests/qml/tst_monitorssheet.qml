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
        property var allMonitors: Preferences.besideMonitors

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

        function test_an_unplugged_monitors_device_waits() {
            Preferences.putBeside("phone", "m3", "right")
            sheet.pick("phone")
            verify(part("placed:phone") !== null)
            Preferences.besideMonitors = allMonitors.filter((m) => m.id !== "m3")
            sheet.refresh()
            verify(part("tray:phone") !== null)
            compare(part("monitorInfo").description, "Comes back when its monitor does.")
            compare(placeOf("phone"), "m3 right", "it keeps its place")
        }

        function test_one_a_shortcut_turned_off_is_turned_on_here() {
            Preferences.besidePlaces = JSON.stringify([{ device: "phone", monitor: "m2", side: "right", off: true }])
            const on = part("besideTurnOn")
            verify(on.visible)
            compare(part("monitorInfo").reason, "Turned off with a shortcut.")
            mouseClick(on)
            verify(!sheet.placeOf("phone").off)
            verify(!on.visible)
        }
    }
}
