// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// The main window's navigation rail at tall and short heights across every
// theme: the paired phone entry stays visible and reachable down to the
// minimum window height, while middle destinations tighten, go compact and
// scroll first.
Item {
    id: root
    width: Theme.railWidth
    height: 740

    NavRail {
        id: rail
        anchors.fill: parent
        page: "home"
        currentDeviceIndex: 0
        currentDeviceName: DeviceList.count > 0 && DeviceList.revision >= 0 ? DeviceList.deviceNameAt(0) : ""
        railPinned: []
    }

    SignalSpy { id: pageSpy; target: rail; signalName: "pageSelected" }
    SignalSpy { id: menuSpy; target: rail; signalName: "deviceMenuRequested" }
    SignalSpy { id: pairSpy; target: rail; signalName: "pairRequested" }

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

    TestCase {
        name: "NavRail"
        when: windowShown

        function init() {
            Preferences.theme = "hive"
            Preferences.colorMode = "dark"
            Preferences.textSize = 100
            Preferences.railDevices = "[]"
            DeviceList.clear()
            DeviceList.append({ deviceId: "p1", name: "Xiaomi 15", kind: "phone", online: true })
            DeviceList.revision++
            root.height = 740
            rail.page = "home"
            rail.railPinned = []
            pageSpy.clear()
            menuSpy.clear()
            pairSpy.clear()
        }

        function cleanup() {
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Preferences.textSize = 100
            Preferences.railDevices = "[]"
        }

        function test_unpinned_phone_stays_visible_at_every_allowed_height_in_all_themes() {
            const themes = ["hive", "bloom", "glass", "graphite", "fluent"]
            const heights = [740, 730, 725, 710, 680, 650, Theme.layout.minWindow[1]]
            const chip = root.find(rail, "railDeviceChip")
            const flick = root.find(rail, "railNavFlick")
            const pair = root.find(rail, "railPairButton")
            verify(chip && flick && pair)

            for (const look of themes) {
                Preferences.theme = look
                for (const h of heights) {
                    root.height = h
                    waitForRendering(rail)
                    verify(chip.visible, look + " at height " + h + ": phone chip stays visible")
                    verify(chip.y >= flick.y + flick.height + 7.5,
                        look + " at height " + h + ": phone chip stays clear of nav flick")
                    verify(chip.y + chip.height <= pair.y,
                        look + " at height " + h + ": phone chip stays above pair button")
                    verify(pair.y + pair.height <= rail.height,
                        look + " at height " + h + ": pair button stays inside rail")
                }
            }
        }

        function test_unpinned_phone_stays_visible_at_largest_text_size() {
            Preferences.textSize = 125
            const chip = root.find(rail, "railDeviceChip")
            const flick = root.find(rail, "railNavFlick")
            const pair = root.find(rail, "railPairButton")
            for (const look of ["hive", "bloom", "glass", "graphite", "fluent"]) {
                Preferences.theme = look
                root.height = Theme.layout.minWindow[1]
                waitForRendering(rail)
                verify(chip.visible, look + " at 125% text and min height")
                verify(chip.y >= flick.y + flick.height + 7.5, look + " chip clear of nav at 125% text")
                verify(chip.y + chip.height <= pair.y, look + " chip above pair at 125% text")
            }
        }

        function test_middle_destinations_compact_then_scroll_and_reveal_selection() {
            const flick = root.find(rail, "railNavFlick")
            const col = root.find(rail, "railNavColumn")
            const settings = root.find(rail, "railNav_settings")
            const home = root.find(rail, "railNav_home")
            verify(flick && col && settings && home)

            // Tall window: full items, no scrolling.
            root.height = 740
            waitForRendering(rail)
            verify(!col.compactItems)
            verify(!flick.overflows)
            compare(flick.contentY, 0)

            // Minimum window height: compact items and scrollable middle list.
            root.height = Theme.layout.minWindow[1]
            waitForRendering(rail)
            verify(col.compactItems)
            verify(flick.overflows)

            // Selecting the last destination brings it into the visible scroll window.
            rail.page = "settings"
            tryVerify(() => settings.y + settings.height <= flick.contentY + flick.height + 0.5)
            verify(settings.y >= flick.contentY - 0.5)

            // Returning to Home scrolls back to the top.
            rail.page = "home"
            tryVerify(() => flick.contentY <= 0.5)

            // Growing the window back clears scrolling.
            root.height = 740
            waitForRendering(rail)
            verify(!flick.overflows)
            compare(flick.contentY, 0)
        }

        function test_pinned_phone_stays_reachable_at_minimum_height() {
            Preferences.railDevices = JSON.stringify(["p1"])
            rail.railPinned = ["p1"]
            const stack = root.find(rail, "railDeviceStack")
            const flick = root.find(rail, "railNavFlick")
            const pair = root.find(rail, "railPairButton")
            verify(stack && flick && pair)

            for (const look of ["hive", "bloom", "glass", "graphite", "fluent"]) {
                Preferences.theme = look
                root.height = Theme.layout.minWindow[1]
                waitForRendering(rail)
                verify(stack.visible, look + " stack visible at min height")
                verify(stack.height >= stack.compactHeight, look + " stack keeps room for a device")
                verify(stack.y >= flick.y + flick.height + 7.5, look + " stack clear of nav flick")
                verify(stack.y + stack.height <= pair.y, look + " stack above pair button")
                compare(stack.itemCount, 1, look + " pinned device stays shown at min height")
            }
        }

        function test_unpinned_phone_chip_stays_clickable_at_minimum_height() {
            root.height = Theme.layout.minWindow[1]
            waitForRendering(rail)
            const chip = root.find(rail, "railDeviceChip")
            const pair = root.find(rail, "railPairButton")
            const home = root.find(rail, "railNav_home")
            mouseClick(chip)
            compare(menuSpy.count, 1)
            mouseClick(pair)
            compare(pairSpy.count, 1)
            mouseClick(home)
            compare(pageSpy.count, 1)
            compare(pageSpy.signalArguments[0][0], "home")
        }
    }
}
