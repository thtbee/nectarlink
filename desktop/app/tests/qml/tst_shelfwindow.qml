// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// The Shelf as clipboard history (#1169): pinned then recent clips, type filters and
// search, pin reordering (#1168), a send bound to the device picked when it was queued,
// Clear recent keeping pins, and closing on a click outside unless it's pinned open (#1239).
Item {
    id: root
    width: 400
    height: 300

    function clip(id, text, extra) {
        return Object.assign({
            id: id, kind: "text", text: text, imageDataUrl: "", deviceName: "Pixel",
            incoming: true, timestamp: 1765000000, pinned: false
        }, extra || {})
    }

    function shelfJson(deviceId) {
        return JSON.stringify({
            hasDevice: true,
            deviceId: deviceId,
            deviceName: deviceId === "d1" ? "Pixel" : "Laptop",
            deviceIsPc: deviceId !== "d1",
            devices: [
                { id: "d1", name: "Pixel", online: false },
                { id: "d2", name: "Laptop", online: true }
            ],
            latestPhoto: null,
            latestScreenshot: null,
            currentClip: null,
            recentFiles: []
        })
    }

    function calls(name) {
        return AppController.shelfCalls.filter(call => call.name === name)
    }

    function buttons(item, text) {
        return findAll(item, it => it.visible && it.text === text && typeof it.clicked === "function")
    }

    function findAll(item, predicate, out) {
        const list = out || []
        if (!item)
            return list
        if (predicate(item))
            list.push(item)
        const kids = item.children || []
        for (let i = 0; i < kids.length; i++)
            findAll(kids[i], predicate, list)
        return list
    }

    Window {
        id: other
        width: 80
        height: 60
        visible: true
    }

    Loader {
        id: loader
        active: false
        sourceComponent: ShelfWindow { transientParent: null }
    }

    TestCase {
        name: "ShelfWindow"
        when: windowShown

        property var shelf: loader.item

        function init() {
            AppController.shelfCalls = []
            AppController.shelfItems = root.shelfJson("d1")
            AppController.clipboardHistory = JSON.stringify([
                root.clip("p1", "first pin", { pinned: true }),
                root.clip("p2", "second pin", { pinned: true }),
                root.clip("p3", "third pin", { pinned: true }),
                root.clip("r1", "a plain note"),
                root.clip("r2", "https://example.com/page"),
                root.clip("r3", "", { kind: "image" })
            ])
            loader.active = true
            tryVerify(() => loader.item && loader.item.visible)
            shelf.keepOpen = true
        }

        function cleanup() {
            loader.active = false
        }

        function rowIds() {
            return shelf.historyRows.map(row => row.clip ? row.clip.id : "#" + row.heading)
        }

        function test_pinned_then_recent() {
            compare(rowIds(), ["#Pinned", "p1", "p2", "p3", "#Recent", "r1", "r2", "r3"])
            verify(shelf.canReorder)
        }

        function test_type_filters() {
            shelf.filter = "links"
            compare(rowIds(), ["#Recent", "r2"])
            shelf.filter = "images"
            compare(rowIds(), ["#Recent", "r3"])
            shelf.filter = "text"
            compare(rowIds(), ["#Pinned", "p1", "p2", "p3", "#Recent", "r1"])
            verify(!shelf.canReorder)
            shelf.filter = "files"
            compare(shelf.historyRows.length, 0)
        }

        function test_search_matches_text_and_hides_reordering() {
            const field = root.findAll(shelf.contentItem, item => item.objectName === "shelfSearch")[0]
            verify(field)
            field.text = "  SECOND "
            compare(rowIds(), ["#Pinned", "p2"])
            verify(!shelf.canReorder)
            field.text = "nothing like this"
            compare(shelf.historyRows.length, 0)
            field.text = ""
            verify(shelf.canReorder)
        }

        function test_move_up_and_down_name_the_right_neighbour() {
            shelf.moveClip("p1", 1)
            shelf.moveClip("p3", -1)
            shelf.moveClip("p2", 1)
            shelf.moveClip("p1", -1)
            shelf.moveClip("p3", 1)
            shelf.moveClip("r1", -1)
            compare(root.calls("movePinned").map(call => call.args), [
                ["p1", "p3"],
                ["p3", "p2"],
                ["p2", ""]
            ])
        }

        function test_queued_send_keeps_the_device_it_was_queued_for() {
            shelf.queueSendToPhone([], "hello", "")
            verify(shelf.undoPending)
            // Picking another device during the Undo doesn't move the send.
            AppController.shelfItems = root.shelfJson("d2")
            shelf.commitPendingSend()
            compare(root.calls("dropToShelf").map(call => call.args[0]), ["d1"])
            verify(!shelf.sentToOnlineDevice)
            compare(shelf.sendDeviceName, "Pixel")
        }

        function test_saved_clip_send_and_undo() {
            shelf.queueSendToPhone([], "", "the copied image", "r3")
            shelf.cancelPendingSend()
            verify(shelf.undoCancelled)
            shelf.queueSendToPhone([], "", "the copied image", "r3")
            shelf.commitPendingSend()
            compare(root.calls("sendClipboardHistory").map(call => call.args), [["d1", "r3"]])
            compare(root.calls("dropToShelf").length, 0)
        }

        function test_closing_sends_what_is_waiting() {
            shelf.queueSendToPhone([], "on the way out", "")
            shelf.dismiss()
            compare(root.calls("dropToShelf").length, 1)
            compare(root.calls("closeShelf").length, 1)
        }

        function test_clear_recent_asks_first() {
            const button = root.buttons(shelf.contentItem, "Clear recent")
            compare(button.length, 1)
            button[0].clicked()
            compare(root.calls("clearRecent").length, 0)
            const confirm = root.buttons(shelf.contentItem, "Clear recent").filter(item => item !== button[0])
            compare(confirm.length, 1)
            confirm[0].clicked()
            compare(root.calls("clearRecent").length, 1)
        }

        function test_clear_recent_hidden_with_only_pins() {
            AppController.clipboardHistory = JSON.stringify([root.clip("p1", "first pin", { pinned: true })])
            compare(root.buttons(shelf.contentItem, "Clear recent").length, 0)
        }

        function test_click_outside_closes_unless_pinned_open() {
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            other.requestActivate()
            tryVerify(() => other.active)
            wait(50)
            compare(root.calls("closeShelf").length, 0)

            shelf.keepOpen = false
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            other.requestActivate()
            tryVerify(() => root.calls("closeShelf").length === 1)
        }
    }
}
