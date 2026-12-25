// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// A device's battery on its button (#1019): when it shows, how it says low
// without the color, and that a new level reaches it.
Item {
    id: root
    width: 420
    height: 420

    BatteryMark { id: mark; deviceRow: 0 }

    RailDeviceStack {
        id: stack
        width: Theme.railWidth
        height: 260
        pinnedIds: ["a", "b", "c"]
    }

    DeviceMenuRow {
        id: menuRow
        x: 120
        width: 280
        deviceRow: 1
        deviceId: "b"
        name: "Tab"
        kind: "tablet"
        model: ""
        online: true
    }

    // One of the sidebar's buttons on its own, mirrored or not.
    Item {
        id: mirrored
        x: 120
        y: 80
        width: 84
        height: 120
        LayoutMirroring.childrenInherit: true
        RailDevice {
            id: single
            width: 84
            height: implicitHeight
            deviceRow: 0
            name: "Pixel"
            kind: "phone"
            online: true
        }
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

    TestCase {
        name: "BatteryMark"
        when: windowShown

        function device(id, name, online, battery) {
            return { deviceId: id, name: name, kind: "phone", online: online, battery: battery,
                charging: false, batteryPlugged: "", batteryPlugInAt: -1 }
        }

        function init() {
            Preferences.batteryOnDevices = true
            DeviceList.clear()
            DeviceList.append(device("a", "Pixel", true, 64))
            DeviceList.append(device("b", "Tab", true, 12))
            DeviceList.append(device("c", "Desk PC", true, -1))
            DeviceList.revision++
        }
        function cleanup() {
            DeviceList.clear()
            DeviceList.revision++
            Preferences.textSize = 100
            Preferences.theme = "bloom"
            mirrored.LayoutMirroring.enabled = false
            single.compact = false
            single.badge = 0
        }

        function text() { return root.find(mark, "batteryMarkText").text }

        function test_theLevelIsInPersiansDigits() {
            Preferences.uiLanguage = "fa"
            compare(text(), "۶۴")
            Preferences.uiLanguage = "en"
            compare(text(), "64")
        }

        function test_showsTheLevelAndFollowsIt() {
            verify(mark.visible)
            compare(text(), "64")
            compare(mark.description, "Battery 64%")
            // As the app changes a row: the list's revision stays as it is.
            DeviceList.setProperty(0, "battery", 63)
            compare(text(), "63")
            DeviceList.setProperty(0, "charging", true)
            verify(root.find(mark, "batteryMarkBolt").visible)
            compare(mark.description, "Battery 63%, charging")
        }

        function test_lowIsSaidWithoutTheColor() {
            verify(!mark.low)
            DeviceList.setProperty(0, "battery", 20)
            verify(mark.low)
            compare(text(), "!20")
            compare(mark.description, "Battery 20%, low")
            verify(!root.find(mark, "batteryMarkFill").visible)
            // On its way up it isn't low.
            DeviceList.setProperty(0, "charging", true)
            verify(!mark.low)
            compare(text(), "20")
        }

        function test_thePhonesOwnLimitDecidesWhatsLow() {
            DeviceList.setProperty(0, "battery", 28)
            verify(!mark.low)
            DeviceList.setProperty(0, "batteryPlugInAt", 30)
            verify(mark.low)
            DeviceList.setProperty(0, "batteryPlugInAt", 10)
            DeviceList.setProperty(0, "battery", 15)
            verify(!mark.low)
        }

        function test_nothingWithoutABatteryAConnectionOrTheSetting() {
            DeviceList.setProperty(0, "online", false)
            verify(!mark.visible)
            compare(mark.description, "")
            DeviceList.setProperty(0, "online", true)
            verify(mark.visible)
            Preferences.batteryOnDevices = false
            verify(!mark.visible)
            Preferences.batteryOnDevices = true
            DeviceList.setProperty(0, "battery", -1)
            verify(!mark.visible)
        }

        function test_everyDeviceInTheSidebarHasItsOwn() {
            const marks = [0, 1, 2].map(i => root.find(root.find(stack, "railPin_" + i), "railDeviceBattery"))
            verify(marks[0].visible)
            verify(marks[1].visible)
            verify(!marks[2].visible, "a PC without a battery")
            const pin = root.find(stack, "railPin_1")
            compare(pin.statusLine, "Tab · Connected · Battery 12%, low")
            compare(pin.spokenStatus, "Tab, connected, Battery 12%, low")
            compare(root.find(stack, "railPin_2").statusLine, "Desk PC · Connected")
            // It stays inside the rail, a full charge on the charger too.
            DeviceList.setProperty(0, "battery", 100)
            DeviceList.setProperty(0, "charging", true)
            const left = marks[0].mapToItem(stack, 0, 0).x
            verify(left >= 0, left)
        }

        // Centered on the circle's lower edge, clear of the icon, the name and the badge (#1714).
        function test_itSitsCenteredUnderTheIcon_data() {
            const rows = []
            for (const theme of ["bloom", "hive", "graphite", "glass", "fluent"])
                for (const textSize of [100, 125, 150])
                    for (const rtl of [false, true])
                        for (const compact of [false, true])
                            rows.push({ tag: [theme, textSize, rtl ? "rtl" : "ltr", compact ? "compact" : "named"].join(" "),
                                theme: theme, textSize: textSize, rtl: rtl, compact: compact })
            return rows
        }
        function test_itSitsCenteredUnderTheIcon(data) {
            Preferences.theme = data.theme
            Preferences.textSize = data.textSize
            mirrored.LayoutMirroring.enabled = data.rtl
            single.compact = data.compact
            single.badge = 12
            DeviceList.setProperty(0, "battery", 100)
            DeviceList.setProperty(0, "charging", true)
            const box = item => item.mapToItem(single, 0, 0, item.width, item.height)
            const circle = root.find(single, "railDeviceCircle")
            const battery = root.find(single, "railDeviceBattery")
            const at = box(battery)
            const cell = box(root.find(single, "batteryMarkCell"))
            fuzzyCompare(cell.x + cell.width / 2, circle.x + circle.width / 2, 1)
            verify(at.x >= 0 && at.x + at.width <= single.width, "inside the button")
            verify(at.y + at.height <= single.height, "above the next one")
            verify(at.y + at.height > circle.y + circle.height, "over the circle's edge")
            const icon = box(root.find(single, "railDeviceIcon"))
            verify(icon.y >= circle.y, icon.y)
            verify(at.y >= icon.y + icon.height - 1, at.y + " under " + (icon.y + icon.height))
            const badge = box(root.find(single, "railDeviceBadge"))
            verify(at.y >= badge.y + badge.height, "clear of the badge")
            if (!data.compact)
                verify(box(root.find(single, "railDeviceLabel")).y >= at.y + at.height, "clear of the name")
        }

        // The dot says connected where no battery does.
        function test_theDotShowsWhereThereIsNoBattery() {
            const dot = root.find(single, "railDeviceStatus")
            const icon = root.find(single, "railDeviceIcon")
            const middle = (icon.parent.height - icon.height) / 2
            verify(!dot.visible)
            verify(icon.y < middle)
            DeviceList.setProperty(0, "battery", -1)
            verify(dot.visible)
            compare(icon.y, middle)
            DeviceList.setProperty(0, "battery", 64)
            verify(!dot.visible)
            Preferences.batteryOnDevices = false
            verify(dot.visible)
        }

        // Larger text makes every button of the sidebar taller alike.
        function test_theSidebarMakesRoomForLargerText() {
            const pins = [0, 1, 2].map(i => root.find(stack, "railPin_" + i))
            const before = pins[0].height
            Preferences.textSize = 150
            verify(pins[0].height > before)
            for (const pin of pins)
                compare(pin.height, stack.itemHeight)
            compare(pins[1].y - pins[0].y, stack.pitch)
            Preferences.batteryOnDevices = false
            compare(pins[0].height, before)
        }

        // Only the row changes when a device drops off in place: the pin's dot follows.
        function test_aPinnedDevicesConnectionIsFollowed() {
            const pin = root.find(stack, "railPin_0")
            verify(pin.online)
            DeviceList.setProperty(0, "online", false)
            verify(!pin.online)
            compare(pin.statusLine, "Pixel · Not connected")
        }

        function test_theDeviceListShowsItToo() {
            verify(root.find(menuRow, "deviceMenuBattery").visible)
            compare(menuRow.Accessible.name, "Tab, Battery 12%, low")
        }
    }
}
