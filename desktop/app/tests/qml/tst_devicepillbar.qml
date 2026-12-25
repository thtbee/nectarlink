// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The top DevicePillBar appears whenever multiple devices are paired, switches
// the active device across pages, and offers "All phones" in Notifications (#913).
Item {
    id: root
    width: 800
    height: 100

    DevicePillBar {
        id: bar
        anchors.left: parent.left
        anchors.right: parent.right
    }

    SignalSpy { id: pickedSpy; target: bar; signalName: "picked" }
    SignalSpy { id: allSpy; target: bar; signalName: "allClicked" }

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
            bar.showAllOption = false
            bar.allSelected = false
            bar.selectedDeviceId = ""
            pickedSpy.clear()
            allSpy.clear()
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
    }
}
