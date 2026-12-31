// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The title bar's devices appear whenever more than one is paired, switch the
// active device across pages, and offer "All phones" in Notifications (#913).
// What doesn't fit in the room they get folds into one chip with a menu.
Item {
    id: root
    width: 800
    height: 100

    DevicePillBar {
        id: bar
        room: 800
        width: implicitWidth
    }

    SignalSpy { id: pickedSpy; target: bar; signalName: "picked" }
    SignalSpy { id: allSpy; target: bar; signalName: "allClicked" }
    SignalSpy { id: moreSpy; target: bar; signalName: "moreRequested" }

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

    function setDevices(items) {
        DeviceList.clear()
        for (const d of items)
            DeviceList.append(d)
        DeviceList.revision++
    }

    TestCase {
        name: "DevicePillBar"
        when: windowShown

        function init() {
            bar.current = 0
            bar.room = 800
            bar.showAllOption = false
            bar.allSelected = false
            bar.selectedDeviceId = ""
            pickedSpy.clear()
            allSpy.clear()
            moreSpy.clear()
            root.setDevices([])
        }

        function test_hidden_with_one_device_and_picks_between_multiple() {
            root.setDevices([{ deviceId: "dev-1", name: "Pixel 9", kind: "phone" }])
            compare(bar.visible, false)

            root.setDevices([
                { deviceId: "dev-1", name: "Pixel 9", kind: "phone" },
                { deviceId: "dev-2", name: "Galaxy Tab", kind: "tablet" }
            ])
            compare(bar.visible, true)
            waitForRendering(bar, 500)

            const c0 = root.find(bar, "deviceBarChip_0")
            const c1 = root.find(bar, "deviceBarChip_1")
            const allChip = root.find(bar, "deviceBarAllChip")
            verify(c0 && c1 && allChip)
            compare(allChip.visible, false)
            compare(c0.selected, true)
            compare(c1.selected, false)

            waitForRendering(c1, 500)
            mouseClick(c1)
            compare(pickedSpy.count, 1)
            compare(pickedSpy.signalArguments[0][0], 1)
            compare(pickedSpy.signalArguments[0][1], "dev-2")

            bar.current = 1
            compare(c0.selected, false)
            compare(c1.selected, true)
        }

        function test_all_phones_option_and_filter_selection() {
            root.setDevices([
                { deviceId: "dev-1", name: "Pixel 9", kind: "phone" },
                { deviceId: "dev-2", name: "Work Phone", kind: "phone" }
            ])
            bar.showAllOption = true
            bar.allSelected = true
            waitForRendering(bar, 500)

            const allChip = root.find(bar, "deviceBarAllChip")
            const c0 = root.find(bar, "deviceBarChip_0")
            const c1 = root.find(bar, "deviceBarChip_1")
            compare(allChip.visible, true)
            compare(allChip.selected, true)
            compare(c0.selected, false)

            bar.allSelected = false
            bar.selectedDeviceId = "dev-2"
            compare(allChip.selected, false)
            compare(c1.selected, true)

            waitForRendering(allChip, 500)
            mouseClick(allChip)
            compare(allSpy.count, 1)
        }

        function shownChips() {
            const list = []
            for (let i = 0; i < DeviceList.count; i++) {
                if (root.find(bar, "deviceBarChip_" + i).visible)
                    list.push(i)
            }
            return list
        }
        function five() {
            root.setDevices(["Pixel 9", "Galaxy S26", "Work Phone", "Desk PC", "Galaxy Tab"].map((name, i) =>
                ({ deviceId: "dev-" + i, name: name, kind: i === 3 ? "laptop" : "phone" })))
        }

        function test_what_doesnt_fit_folds_into_one_chip_with_a_menu() {
            five()
            const more = root.find(bar, "deviceBarMoreChip")
            compare(shownChips(), [0, 1, 2, 3, 4])
            verify(!more.visible)
            compare(bar.implicitWidth, bar.naturalWidth)

            bar.room = 330
            const some = shownChips()
            verify(some.length > 1 && some.length < 5, "some fit: " + some)
            compare(some, [0, 1, 2, 3, 4].slice(0, some.length), "in order")
            verify(more.visible)
            compare(more.text, "+" + (5 - some.length))
            compare(more.Accessible.name, "More devices")
            verify(bar.implicitWidth <= bar.room)

            // The one the pages show doesn't fold.
            bar.current = 4
            verify(shownChips().indexOf(4) >= 0)
            verify(bar.implicitWidth <= bar.room)

            waitForRendering(more, 500)
            mouseClick(more)
            compare(moreSpy.count, 1)
            verify(moreSpy.signalArguments[0][0] === more)
            const entries = moreSpy.signalArguments[0][1]
            compare(entries.length + shownChips().length, 5)
            const last = entries[entries.length - 1]
            compare(last.key, "dev-3")
            compare(last.label, "Desk PC")
            bar.pick(last.key)
            compare(pickedSpy.count, 1)
            compare(pickedSpy.signalArguments[0][0], 3)
            compare(pickedSpy.signalArguments[0][1], "dev-3")
            // Unpaired while the menu was open.
            bar.pick("dev-9")
            compare(pickedSpy.count, 1)
        }

        function test_with_no_room_at_all_every_device_is_in_the_menu() {
            five()
            bar.showAllOption = true
            bar.allSelected = true
            bar.room = bar.leastWidth
            const more = root.find(bar, "deviceBarMoreChip")
            compare(shownChips(), [])
            verify(!root.find(bar, "deviceBarAllChip").visible)
            compare(more.text, "+6")
            compare(bar.implicitWidth, bar.leastWidth)
            const entries = bar.foldedEntries()
            compare(entries.map(entry => entry.key), ["", "dev-0", "dev-1", "dev-2", "dev-3", "dev-4"])
            compare(entries[0].checked, true, "and says which one it is")
            compare(entries[1].checked, undefined)
            bar.pick("")
            compare(allSpy.count, 1)
        }

        function test_long_names_get_shorter_before_any_folds() {
            root.setDevices([
                { deviceId: "dev-1", name: "Samsung Galaxy S26 Ultra from the office", kind: "phone" },
                { deviceId: "dev-2", name: "Pixel 9", kind: "phone" }
            ])
            const long = root.find(bar, "deviceBarChip_0")
            const natural = long.width
            verify(natural > bar.longest)
            bar.room = bar.naturalWidth - 10
            compare(long.width, bar.longest)
            compare(shownChips(), [0, 1])
            verify(!root.find(bar, "deviceBarMoreChip").visible)
            bar.room = 800
            compare(long.width, natural)
        }

        function test_the_window_doesnt_move_by_the_chips() {
            let hole = null
            for (const item of bar.resources) {
                if (item.objectName === "captionHole")
                    hole = item
            }
            verify(hole)
            verify(hole.target === bar)
        }
    }
}
