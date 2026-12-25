// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The Shelf's device picker (#1167): with one device it's just its name; with
// more it lists them, the one in use checked, and picking one, by mouse or
// keyboard, says which.
Item {
    id: root
    width: 348
    height: 400

    readonly property var oneDevice: [
        { id: "a", name: "Pixel", isPc: false, online: true }
    ]
    readonly property var threeDevices: [
        { id: "a", name: "Pixel", isPc: false, online: true },
        { id: "b", name: "Tablet", isPc: false, online: false },
        { id: "c", name: "Desk PC", isPc: true, online: true }
    ]

    ShelfDevicePicker {
        id: picker
        x: 50
        y: 20
        menu: shelfMenu
        currentId: "a"
        text: "Pixel"
    }

    ContextMenu {
        id: shelfMenu
    }

    SignalSpy { id: pickedSpy; target: picker; signalName: "picked" }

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

    // The menu's entry for `key`, as shown.
    function entry(key) {
        let hit = null
        const walk = (item) => {
            if (!item || hit) return
            if (item.visible && item.modelData !== undefined && typeof item.choose === "function"
                    && item.modelData.key === key)
                hit = item
            const kids = item.children || []
            for (let i = 0; i < kids.length; i++)
                walk(kids[i])
        }
        walk(shelfMenu)
        return hit
    }

    // The key of the entry with keyboard focus.
    function focusedKey() {
        const focused = root.Window.activeFocusItem
        return focused && focused.modelData ? String(focused.modelData.key) : ""
    }

    TestCase {
        name: "ShelfDevicePicker"

        function test_name_recovers_after_a_narrow_layout() {
            picker.devices = root.threeDevices
            const label = root.find(picker, "shelfDeviceName")
            try {
                picker.width = 1
                compare(label.width, 0)
                picker.width = picker.implicitWidth
                verify(label.width > 0)
                compare(label.width, label.implicitWidth)
            } finally {
                picker.width = undefined
            }
        }
        when: windowShown

        function init() {
            shelfMenu.close()
            picker.devices = root.threeDevices
            picker.currentId = "a"
            picker.text = "Pixel"
            pickedSpy.clear()
            root.forceActiveFocus()
            waitForRendering(picker, 500)
        }

        function test_one_device_is_just_its_name() {
            picker.devices = root.oneDevice
            verify(!picker.canPick)
            verify(!picker.activeFocusOnTab, "nothing for Tab to stop at")
            verify(!root.find(picker, "shelfDeviceChevron").visible)
            mouseClick(picker)
            verify(!shelfMenu.opened, "nothing to pick from")
            compare(root.find(picker, "shelfDeviceName").text, "Pixel")
        }

        function test_no_device_is_just_the_text() {
            picker.devices = []
            picker.text = "No phone connected"
            verify(!picker.canPick)
            compare(root.find(picker, "shelfDeviceName").text, "No phone connected")
        }

        function test_a_click_lists_every_device_with_the_one_in_use_checked() {
            verify(picker.canPick)
            verify(root.find(picker, "shelfDeviceChevron").visible)
            mouseClick(picker)
            verify(shelfMenu.opened)
            const list = shelfMenu.entries
            compare(list.length, 3)
            compare(list.map((e) => e.key).join(","), "a,b,c")
            compare(list[0].label, "Pixel")
            compare(list[0].checked, true)
            compare(list[1].checked, false)
            verify(list[1].hint.length > 0, "an offline device says so")
            compare(list[0].hint, "")
            compare(list[2].icon, Icons.laptop)
            compare(list[0].icon, Icons.phone)
        }

        function test_picking_another_says_which() {
            mouseClick(picker)
            wait(0)
            mouseClick(root.entry("c"))
            compare(pickedSpy.count, 1)
            compare(pickedSpy.signalArguments[0][0], "c")
            verify(!shelfMenu.opened)
        }

        function test_the_keyboard_opens_the_list_and_picks() {
            picker.forceActiveFocus(Qt.TabFocusReason)
            verify(picker.activeFocusOnTab)
            keyClick(Qt.Key_Space)
            verify(shelfMenu.opened)
            tryVerify(() => root.focusedKey() === "a", 1000, "the first device has focus")
            keyClick(Qt.Key_Down)
            compare(root.focusedKey(), "b")
            keyClick(Qt.Key_Return)
            compare(pickedSpy.count, 1)
            compare(pickedSpy.signalArguments[0][0], "b")
            verify(!shelfMenu.opened)
        }

        function test_escape_closes_without_a_pick() {
            picker.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Down)
            verify(shelfMenu.opened)
            tryVerify(() => root.focusedKey() === "a", 1000)
            keyClick(Qt.Key_Escape)
            verify(!shelfMenu.opened)
            compare(pickedSpy.count, 0)
            tryVerify(() => picker.activeFocus, 1000, "focus goes back to the picker")
            tryVerify(() => !picker.listing, 1000)
        }

        // Another menu over the Shelf picking something isn't a device pick.
        function test_only_its_own_list_picks() {
            shelfMenu.openAt(root, 10, 10, [{ key: "other", label: "Other" }], false)
            wait(0)
            mouseClick(root.entry("other"))
            compare(pickedSpy.count, 0)
        }
    }
}
