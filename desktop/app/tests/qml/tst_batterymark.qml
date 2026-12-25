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
        function cleanup() { DeviceList.clear(); DeviceList.revision++ }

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
