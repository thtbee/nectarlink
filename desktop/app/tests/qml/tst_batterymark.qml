// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A device's battery in the device list (#1019): when it shows, how it says low
// without the color, and that a new level reaches it. The sidebar's buttons have
// a dot for the connection and no battery.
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
            DeviceList.clear()
            DeviceList.append(device("a", "Pixel", true, 64))
            DeviceList.append(device("b", "Tab", true, 12))
            DeviceList.append(device("c", "Desk PC", true, -1))
            DeviceList.revision++
        }
        function cleanup() {
            DeviceList.clear()
            DeviceList.revision++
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

        function test_nothingWithoutABatteryOrAConnection() {
            DeviceList.setProperty(0, "online", false)
            verify(!mark.visible)
            compare(mark.description, "")
            DeviceList.setProperty(0, "online", true)
            verify(mark.visible)
            DeviceList.setProperty(0, "battery", -1)
            verify(!mark.visible)
        }

        // Home and the device list have the level; a button says only whether it's connected.
        function test_theSidebarHasADotAndNoBattery() {
            for (const i of [0, 1, 2]) {
                const pin = root.find(stack, "railPin_" + i)
                compare(root.find(pin, "batteryMarkCell"), null)
                verify(root.find(pin, "railDeviceStatus").visible)
            }
            compare(root.find(stack, "railPin_1").statusLine, "Tab · Connected")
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
