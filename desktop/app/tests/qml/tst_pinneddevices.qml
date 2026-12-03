// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// Pinned devices on the left sidebar (#873): pinning from DeviceMenu, hiding
// already-pinned devices behind "More devices", reordering, and unpinning.
Item {
    id: root
    width: 500
    height: 500

    Item {
        x: 0; y: 0
        width: 84; height: parent.height
        PinnedDevicesRail {
            id: rail
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 20
        }
    }

    DeviceMenu {
        id: menu
        anchors.fill: parent
    }

    SignalSpy { id: railPickedSpy; target: rail; signalName: "picked" }
    SignalSpy { id: menuPickedSpy; target: menu; signalName: "picked" }
    SignalSpy { id: moreSpy; target: rail; signalName: "moreRequested" }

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
        name: "PinnedDevices"
        when: windowShown

        function init() {
            Preferences.pinnedDevices = "[]"
            menu.close()
            menu.unpinnedOnly = false
            menu.hiddenIds = []
            menu.current = 0
            menu.badges = ({})
            rail.current = 0
            rail.badges = ({})
            rail.maxVisiblePins = 4
            railPickedSpy.clear()
            menuPickedSpy.clear()
            moreSpy.clear()
            root.setDevices([
                { deviceId: "dev-1", name: "Pixel 9", kind: "phone", model: "Pixel 9", online: true },
                { deviceId: "dev-2", name: "Galaxy Tab", kind: "tablet", model: "Tab S9", online: false },
                { deviceId: "dev-3", name: "Work Phone", kind: "phone", model: "OnePlus", online: true }
            ])
            wait(30)
        }

        function test_pin_reorder_unpin_and_more_devices_menu() {
            compare(rail.hasPinned, false)
            menu.open()
            waitForRendering(menu)

            // Pin two devices from DeviceMenu without selecting/closing the menu.
            const pin1 = root.find(menu, "pinDevice_dev-1")
            const pin2 = root.find(menu, "pinDevice_dev-2")
            verify(pin1 && pin2)
            mouseClick(pin1)
            mouseClick(pin2)
            compare(menu.opened, true)
            compare(menuPickedSpy.count, 0)
            compare(Preferences.pinnedDevices, '["dev-1","dev-2"]')
            compare(rail.hasPinned, true)
            compare(rail.shownPins.length, 2)
            compare(rail.unpinnedCount, 1)

            // Opening DeviceMenu with unpinnedOnly hides dev-1 and dev-2 so there are no duplicates.
            menu.unpinnedOnly = true
            menu.hiddenIds = rail.shownPinIds
            compare(menu.visibleDeviceCount, 1)

            // Close the modal overlay before clicking items on the rail underneath.
            menu.close()
            tryVerify(() => !menu.visible)
            waitForRendering(rail)

            // "More devices" shows unpinned count badge when dev-3 has notifications.
            rail.badges = { "dev-1": 2, "dev-3": 5 }
            compare(rail.unpinnedBadge, 5)
            const moreBtn = root.find(rail, "moreDevicesButton")
            verify(moreBtn && moreBtn.visible)
            mouseClick(moreBtn)
            compare(moreSpy.count, 1)

            const p1Item = root.find(rail, "pinnedDevice_dev-2")
            verify(p1Item)
            mouseClick(p1Item)
            compare(railPickedSpy.count, 1)
            compare(railPickedSpy.signalArguments[0][0], 1)

            // Reorder moves dev-2 above dev-1.
            rail.movePin("dev-2", 0)
            compare(Preferences.pinnedDevices, '["dev-2","dev-1"]')

            // Pinning the third device leaves 0 unpinned devices -> More button hides.
            rail.togglePin("dev-3")
            compare(rail.unpinnedCount, 0)
            compare(moreBtn.visible, false)

            // Unpinning all returns to the empty state cleanly.
            rail.togglePin("dev-2")
            rail.togglePin("dev-1")
            rail.togglePin("dev-3")
            compare(rail.hasPinned, false)
            compare(Preferences.pinnedDevices, "[]")
        }
    }
}
