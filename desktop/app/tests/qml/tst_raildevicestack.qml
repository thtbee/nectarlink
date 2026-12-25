// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Devices pinned to the sidebar (#873): what fits, what they say, long names
// on two lines (#1066), picking, reordering by keyboard, menu and drag.
Item {
    id: root
    width: 320
    height: 420

    property int current: 0
    // As MainWindow reads them: paired pins only, in the user's order.
    readonly property var pinned: {
        let ids = []
        try { ids = JSON.parse(Preferences.railDevices) } catch (e) { ids = [] }
        return DeviceList.count >= 0 && DeviceList.revision >= 0 ? ids.filter(id => DeviceList.rowOf(id) >= 0) : []
    }

    RailDeviceStack {
        id: stack
        width: Theme.railWidth
        height: 200
        pinnedIds: root.pinned
        currentIndex: root.current
    }

    SignalSpy { id: pickedSpy; target: stack; signalName: "picked" }
    SignalSpy { id: moreSpy; target: stack; signalName: "moreRequested" }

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

    FontMetrics { id: metrics }

    TestCase {
        name: "RailDeviceStack"
        when: windowShown

        function init() {
            root.setDevices([
                { deviceId: "a", name: "Pixel", kind: "phone", online: true },
                { deviceId: "b", name: "Tab", kind: "tablet", online: false },
                { deviceId: "c", name: "Laptop", kind: "laptop", online: true }
            ])
            Preferences.railDevices = JSON.stringify(["a", "b"])
            stack.height = 200
            stack.badges = ({})
            root.current = 0
            pickedSpy.clear()
            moreSpy.clear()
        }

        // Two words that take a label's two lines, whatever font the test finds:
        // each is over half as wide as the label.
        function twoLineName() {
            const label = root.find(root.find(stack, "railPin_0"), "railDeviceLabel")
            metrics.font = label.font
            let word = "D"
            while (metrics.advanceWidth(word) < label.width * 0.6)
                word += "e"
            verify(metrics.advanceWidth(word) < label.width, "a word fits a line")
            return word + " " + word
        }

        function test_fit_uses_names_then_compact_then_folds() {
            compare(stack.need(3, 38), 118)
            compare(stack.need(0, 52), 0)
            // The default 740 px window leaves 121 px: one pin and More with names...
            compare(stack.fit(121, 1, true), { pins: 1, more: true, compact: false, tall: false })
            // ...two pins and More without them (#873, Q3).
            compare(stack.fit(121, 2, true), { pins: 2, more: true, compact: true, tall: false })
            compare(stack.fit(121, 2, false), { pins: 2, more: false, compact: false, tall: false })
            // Only then do pins fold into More, in order.
            compare(stack.fit(121, 3, true), { pins: 2, more: true, compact: true, tall: false })
            compare(stack.fit(100, 3, false), { pins: 1, more: true, compact: true, tall: false })
            // Maximized on a 1080p screen.
            compare(stack.fit(380, 6, true), { pins: 6, more: true, compact: false, tall: false })
            // Room for one item: More, standing for the device shown.
            compare(stack.fit(38, 2, true), { pins: 0, more: true, compact: true, tall: false })
            compare(stack.fit(37, 2, true), { pins: 0, more: false, compact: true, tall: false })
            compare(stack.fit(-20, 2, true), { pins: 0, more: false, compact: true, tall: false })
        }

        function test_fit_gives_long_names_two_lines_while_they_fit() {
            compare(stack.tallHeight, 66, "one more 14 px caption line")
            // A name needing two lines: tall items while they fit...
            compare(stack.fit(202, 2, true, true), { pins: 2, more: true, compact: false, tall: true })
            // ...then one line, cut short, before going without names.
            compare(stack.fit(201, 2, true, true), { pins: 2, more: true, compact: false, tall: false })
            compare(stack.fit(121, 2, true, true), { pins: 2, more: true, compact: true, tall: false })
            compare(stack.fit(100, 3, false, true), { pins: 1, more: true, compact: true, tall: false })
            // Short names never take the room.
            compare(stack.fit(400, 2, true, false), { pins: 2, more: true, compact: false, tall: false })
            compare(stack.fit(400, 0, false, true), { pins: 0, more: false, compact: false, tall: false })
        }

        function test_short_names_keep_one_line() {
            stack.height = 400
            waitForRendering(stack, 500)
            verify(!stack.namesWrap)
            verify(!stack.twoLines)
            compare(stack.tallNeed, stack.fullNeed)
            const pin0 = root.find(stack, "railPin_0")
            const label = root.find(pin0, "railDeviceLabel")
            compare(pin0.height, 52)
            compare(label.maximumLineCount, 1)
            compare(label.lineCount, 1)
            compare(stack.pitch, 54)
        }

        function test_long_name_wraps_to_two_lines_then_elides() {
            const name = twoLineName()
            root.setDevices([
                { deviceId: "a", name: "Pixel", kind: "phone", online: true },
                { deviceId: "b", name: name, kind: "laptop", online: false },
                { deviceId: "c", name: "Laptop", kind: "laptop", online: true }
            ])
            stack.height = 400
            waitForRendering(stack, 500)
            verify(stack.namesWrap)
            verify(stack.twoLines)
            compare(stack.itemHeight, stack.tallHeight)
            const pin0 = root.find(stack, "railPin_0")
            const pin1 = root.find(stack, "railPin_1")
            const more = root.find(stack, "railMore")
            // Every item grows alike, so the circles keep one rhythm.
            compare(pin0.height, stack.tallHeight)
            compare(pin1.height, stack.tallHeight)
            compare(more.height, stack.tallHeight)
            compare(pin1.y - pin0.y, stack.tallHeight + stack.gap)
            const shortLabel = root.find(pin0, "railDeviceLabel")
            const longLabel = root.find(pin1, "railDeviceLabel")
            compare(shortLabel.lineCount, 1, "a short name stays on one line")
            compare(longLabel.maximumLineCount, 2)
            compare(longLabel.lineCount, 2)
            verify(!longLabel.truncated)
            verify(longLabel.y + longLabel.height <= pin1.height)
            // The whole name is still in the tooltip and spoken.
            compare(pin1.tip, name + " · Not connected")
            compare(pin1.Accessible.name, name + ", not connected")

            // Too long for two lines: cut short on the second.
            root.setDevices([
                { deviceId: "a", name: "Pixel", kind: "phone", online: true },
                { deviceId: "b", name: "The big laptop in the living room upstairs by the window", kind: "laptop", online: false },
                { deviceId: "c", name: "Laptop", kind: "laptop", online: true }
            ])
            waitForRendering(stack, 500)
            const elided = root.find(root.find(stack, "railPin_1"), "railDeviceLabel")
            compare(elided.lineCount, 2)
            verify(elided.truncated)
            compare(root.find(stack, "railPin_1").Accessible.name,
                "The big laptop in the living room upstairs by the window, not connected")

            // No room for tall items: one line, cut short, as before.
            stack.height = 200
            waitForRendering(stack, 500)
            verify(stack.namesWrap)
            verify(!stack.twoLines)
            verify(!stack.compact)
            const squeezed = root.find(root.find(stack, "railPin_1"), "railDeviceLabel")
            compare(root.find(stack, "railPin_1").height, 52)
            compare(squeezed.maximumLineCount, 1)
            compare(squeezed.lineCount, 1)
            verify(squeezed.truncated)
        }

        function test_unpinned_device_more_stands_for_counts() {
            // c isn't pinned; showing it, More carries its name.
            const name = twoLineName()
            root.setDevices([
                { deviceId: "a", name: "Pixel", kind: "phone", online: true },
                { deviceId: "b", name: "Tab", kind: "tablet", online: false },
                { deviceId: "c", name: name, kind: "laptop", online: true }
            ])
            stack.height = 400
            verify(!stack.namesWrap, "a device More doesn't show doesn't count")
            root.current = 2
            verify(stack.namesWrap)
            waitForRendering(stack, 500)
            const more = root.find(stack, "railMore")
            verify(more.showsDevice)
            compare(root.find(more, "railDeviceLabel").lineCount, 2)
        }

        function test_drag_arithmetic() {
            compare(stack.slotDuringDrag(1, -1, -1), 1)
            compare(stack.slotDuringDrag(0, 0, 2), 0, "the dragged one keeps its index")
            compare(stack.slotDuringDrag(1, 0, 2), 0)
            compare(stack.slotDuringDrag(2, 0, 2), 1)
            compare(stack.slotDuringDrag(3, 0, 2), 3)
            compare(stack.slotDuringDrag(0, 2, 0), 1)
            compare(stack.slotDuringDrag(1, 2, 0), 2)
            compare(stack.pitch, 54)
            compare(stack.dropIndex(0, 2), 0)
            compare(stack.dropIndex(30, 2), 1)
            compare(stack.dropIndex(500, 2), 1)
            compare(stack.dropIndex(-40, 2), 0)
        }

        function test_status_in_words_and_dimmed_offline() {
            waitForRendering(stack, 500)
            const pin0 = root.find(stack, "railPin_0")
            const pin1 = root.find(stack, "railPin_1")
            const more = root.find(stack, "railMore")
            verify(pin0 && pin1 && more)
            compare(pin0.deviceId, "a")
            compare(pin0.Accessible.name, "Pixel, connected")
            compare(pin1.Accessible.name, "Tab, not connected")
            compare(root.find(pin0, "railDeviceLabel").opacity, 1)
            compare(root.find(pin1, "railDeviceLabel").opacity, 0.6)
            compare(pin0.Accessible.description, Qt.platform.os === "osx"
                ? "Command+Shift+Up or Command+Shift+Down moves it."
                : "Ctrl+Shift+Up or Ctrl+Shift+Down moves it.")
            // c isn't pinned, so More shows, and the device shown is a pin.
            verify(more.visible)
            verify(!more.showsDevice)
            compare(more.Accessible.name, "More devices")
            compare(root.find(more, "railDeviceLabel").text, "More")
        }

        function test_selection_follows_the_device_and_a_click_picks_by_id() {
            waitForRendering(stack, 500)
            const pin0 = root.find(stack, "railPin_0")
            const pin1 = root.find(stack, "railPin_1")
            verify(pin0.selected)
            verify(!pin1.selected)
            root.current = 1
            verify(!pin0.selected)
            verify(pin1.selected)

            // The device list sorts again (b comes online first): the rail keeps
            // its order and its items, and a click picks a's new row.
            DeviceList.move(1, 0, 1)
            DeviceList.revision++
            compare(root.find(stack, "railPin_0"), pin0, "not built again")
            compare(pin0.deviceId, "a")
            mouseClick(pin0)
            compare(pickedSpy.count, 1)
            compare(pickedSpy.signalArguments[0][0], 1)

            mouseClick(root.find(stack, "railMore"))
            compare(moreSpy.count, 1)
        }

        function test_badges_skip_the_device_shown() {
            stack.badges = ({ a: 3, b: 2, c: 5 })
            waitForRendering(stack, 500)
            const pin0 = root.find(stack, "railPin_0")
            const pin1 = root.find(stack, "railPin_1")
            const more = root.find(stack, "railMore")
            compare(pin0.badge, 0)
            compare(pin1.badge, 2)
            compare(more.badge, 5)
            compare(pin1.Accessible.name, "Tab, not connected, 2 new")

            // Showing c, which isn't pinned: More stands for it, selected.
            root.current = 2
            verify(more.showsDevice)
            verify(more.selected)
            compare(more.name, "Laptop")
            compare(more.badge, 0)
            compare(pin0.badge, 3)
            compare(more.Accessible.name, "More devices, showing Laptop, connected")
        }

        function test_short_rail_goes_compact_then_folds() {
            stack.height = 121
            waitForRendering(stack, 500)
            verify(stack.compact)
            compare(stack.shownIds, ["a", "b"])
            const pin0 = root.find(stack, "railPin_0")
            compare(pin0.height, 38)
            verify(!root.find(pin0, "railDeviceLabel").visible)

            stack.height = 80
            compare(stack.shownIds, ["a"])
            compare(stack.foldedIds, ["b"])
            // b is folded: More stands for it while it's shown.
            root.current = 1
            verify(stack.moreShowsDevice)
            compare(stack.menuEntries("b")[0].key, "unpin")
        }

        function test_keyboard_moves_a_pin_and_keeps_focus() {
            waitForRendering(stack, 500)
            root.find(stack, "railPin_0").forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Down)
            compare(Preferences.railDevices, JSON.stringify(["a", "b"]), "plain arrows don't move it")
            keyClick(Qt.Key_Down, Qt.ControlModifier | Qt.ShiftModifier)
            tryCompare(Preferences, "railDevices", JSON.stringify(["b", "a"]))
            tryVerify(() => {
                const moved = root.find(stack, "railPin_1")
                return moved !== null && moved.deviceId === "a" && moved.activeFocus
            })
            // Already last: nothing moves.
            keyClick(Qt.Key_Down, Qt.ControlModifier | Qt.ShiftModifier)
            wait(50)
            compare(Preferences.railDevices, JSON.stringify(["b", "a"]))
            keyClick(Qt.Key_Up, Qt.ControlModifier | Qt.ShiftModifier)
            tryCompare(Preferences, "railDevices", JSON.stringify(["a", "b"]))
        }

        function test_menu_moves_unpins_and_pins() {
            compare(stack.menuEntries("a").map(e => e.key), ["down", "unpin"])
            compare(stack.menuEntries("b").map(e => e.key), ["up", "unpin"])
            compare(stack.menuEntries("c").map(e => e.key), ["pin"])
            stack.act("down", "a")
            compare(Preferences.railDevices, JSON.stringify(["b", "a"]))
            stack.act("unpin", "a")
            compare(Preferences.railDevices, JSON.stringify(["b"]))
            stack.act("pin", "c")
            compare(Preferences.railDevices, JSON.stringify(["b", "c"]))
        }

        function test_drag_reorders_and_a_release_outside_cancels() {
            waitForRendering(stack, 500)
            // Full items from the bottom: More at 148, b at 94, a at 40.
            compare(stack.contentTop, 40)
            const x = stack.width / 2
            mousePress(stack, x, 60)
            mouseMove(stack, x, 80, -1, Qt.LeftButton)
            mouseMove(stack, x, 120, -1, Qt.LeftButton)
            compare(stack.dragFrom, 0)
            compare(stack.dragTo, 1)
            mouseRelease(stack, x, 120)
            tryCompare(Preferences, "railDevices", JSON.stringify(["b", "a"]))
            compare(pickedSpy.count, 0, "a drag doesn't pick the device")

            waitForRendering(stack, 500)
            mousePress(stack, x, 60)
            mouseMove(stack, x, 80, -1, Qt.LeftButton)
            mouseMove(stack, 300, 120, -1, Qt.LeftButton)
            mouseRelease(stack, 300, 120)
            compare(stack.dragFrom, -1)
            wait(50)
            compare(Preferences.railDevices, JSON.stringify(["b", "a"]), "let go outside: nothing moves")
            compare(pickedSpy.count, 0)
        }
    }
}
