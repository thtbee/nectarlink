// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The device list by the rail with devices pinned (#873): pins in the rail
// are left out, pins that didn't fit come first, and the pin button pins
// without picking the device or closing the list.
Item {
    id: root
    width: 600
    height: 500

    DeviceMenu {
        id: menu
        pinned: {
            try { return JSON.parse(Preferences.railDevices) } catch (e) { return [] }
        }
    }

    SignalSpy { id: pickedSpy; target: menu; signalName: "picked" }
    SignalSpy { id: shareSpy; target: menu; signalName: "shareRequested" }

    // The row for a device that's showing: a hidden one stays in the list
    // (as a pinned one does in the device list's own copy).
    function row(deviceId) {
        return findShown(menu, "deviceRow_" + deviceId)
    }
    function findShown(item, name) {
        if (!item || !item.visible) return null
        if (item.objectName === name) return item
        const kids = item.children || []
        for (let i = 0; i < kids.length; i++) {
            const hit = findShown(kids[i], name)
            if (hit) return hit
        }
        return null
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

    function setDevices(count) {
        DeviceList.clear()
        const names = ["a", "b", "c", "d", "e", "f", "g", "h", "i"]
        for (let i = 0; i < count; i++)
            DeviceList.append({ deviceId: names[i], name: "Phone " + names[i].toUpperCase(), kind: "phone",
                                model: "", online: i !== 1 })
        DeviceList.revision++
    }

    TestCase {
        name: "DeviceMenu"
        when: windowShown

        function init() {
            menu.close()
            root.setDevices(3)
            Preferences.railDevices = "[]"
            menu.excluded = []
            menu.folded = []
            menu.current = 0
            pickedSpy.clear()
            shareSpy.clear()
        }

        function test_nothing_pinned_lists_every_device() {
            menu.open()
            waitForRendering(menu, 500)
            verify(root.row("a") && root.row("b") && root.row("c"))
            verify(!root.find(menu, "pinnedLabel").visible)
            mouseClick(root.row("b"))
            compare(pickedSpy.count, 1)
            compare(pickedSpy.signalArguments[0][0], 1)
            verify(!menu.opened)
        }

        function test_pins_in_the_rail_are_left_out_and_folded_ones_come_first() {
            menu.open()
            waitForRendering(menu, 500)
            const card = root.find(menu, "deviceMenuCard")
            const tall = card.height
            menu.close()

            Preferences.railDevices = JSON.stringify(["a", "c"])
            menu.excluded = ["a"]
            menu.folded = ["c"]
            menu.open()
            waitForRendering(menu, 500)
            verify(root.row("a") === null, "shown in the rail")
            verify(root.find(menu, "pinnedLabel").visible)
            const folded = root.row("c")
            const other = root.row("b")
            verify(folded && other)
            verify(folded.mapToItem(root, 0, 0).y < other.mapToItem(root, 0, 0).y, "folded pins first")
            verify(folded.pinned)
            verify(!other.pinned)
            verify(card.height < tall, "the card shrinks with the rows left out")

            // The lists from the rail change while it's open: its rows stay put.
            menu.excluded = []
            menu.folded = []
            verify(root.row("a") === null)
            verify(root.row("c") === folded)
        }

        function test_the_pin_button_pins_without_picking_or_closing() {
            menu.open()
            waitForRendering(menu, 500)
            const r = root.row("b")
            const pin = root.find(r, "devicePin")
            verify(pin)
            compare(pin.label, "Pin Phone B to the sidebar")
            mouseClick(pin)
            compare(Preferences.railDevices, JSON.stringify(["b"]))
            compare(pickedSpy.count, 0, "the row underneath didn't take the click")
            verify(menu.opened)
            compare(pin.label, "Unpin Phone B from the sidebar")
            compare(pin.opacity, 1, "a pinned row shows its pin")
            mouseClick(pin)
            compare(Preferences.railDevices, "[]")
            compare(pickedSpy.count, 0)
        }

        function test_the_pin_is_a_tab_stop_after_its_row() {
            menu.open()
            waitForRendering(menu, 500)
            const r = root.row("a")
            r.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Tab)
            const pin = root.find(r, "devicePin")
            verify(pin.activeFocus)
            compare(pin.opacity, 1)
            keyClick(Qt.Key_Space)
            compare(Preferences.railDevices, JSON.stringify(["a"]))
            verify(menu.opened)
        }

        function test_a_full_list_takes_no_more_pins() {
            root.setDevices(9)
            Preferences.railDevices = JSON.stringify(["a", "b", "c", "d", "e", "f", "g", "h"])
            menu.open()
            waitForRendering(menu, 500)
            verify(menu.pinsFull)
            verify(!root.find(root.row("i"), "devicePin").enabled)
            verify(root.find(root.row("a"), "devicePin").enabled, "unpinning still works")
            verify(root.find(menu, "pinsFullNote").visible)
        }

        // Share by QR code (#1229) works without a paired device, so it sits
        // under Pair a new device.
        function test_share_by_qr_code_closes_the_list_and_asks_for_the_sheet() {
            menu.open()
            waitForRendering(menu, 500)
            const share = root.findShown(menu, "deviceMenuShareRow")
            verify(share)
            verify(share.y > root.findShown(menu, "deviceMenuPairRow").y)
            mouseClick(share)
            compare(shareSpy.count, 1)
            compare(pickedSpy.count, 0)
            verify(!menu.opened)
        }
    }
}
