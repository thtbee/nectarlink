// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// The Shelf as clipboard history (#1169): pinned then recent clips, type filters and
// search, pin reordering (#1168), a send bound to the device picked when it was queued,
// Clear recent keeping pins, and closing on a click outside unless it's pinned open (#1239),
// also when it opened without focus over a full-screen app or Windows refused it focus,
// and staying open for a file dragged in from another app (#1324).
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

    // An item by its objectName, also one a Repeater made: findChild walks
    // the QObject tree, which doesn't hold a Repeater's delegates.
    function named(item, name) {
        return findAll(item.contentItem || item, it => it.objectName === name)[0] || null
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
            AppController.applyClipboardHistoryPolicy(false, 50, 604800)
            AppController.shelfCopySucceeds = true
            Preferences.shelfControls = "{}"
            Preferences.shelfGeometry = "null"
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
            // It asks for focus as it opens.
            tryVerify(() => loader.item.wasActive)
            shelf.keepOpen = true
        }

        function cleanup() {
            loader.active = false
            AppController.shelfNoActivate = false
            AppController.pointerHeld = false
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Preferences.seed = ""
        }

        // Two quick taps on an item, so its TapHandler sees a double tap. Not
        // mouseDoubleClickSequence: QtTest moves its mouse clock on by 500 ms
        // after every release, past the double-click interval, so a TapHandler
        // never counts a second mouse tap (it ignores the synthetic DblClick).
        // Touch events carry real timestamps.
        function doubleTap(item) {
            for (let i = 0; i < 2; i++) {
                touchEvent(item).press(0, item, item.width / 2, item.height / 2).commit()
                touchEvent(item).release(0, item, item.width / 2, item.height / 2).commit()
            }
        }

        function lastWatch() {
            const list = root.calls("watchOutside")
            return list.length > 0 ? list[list.length - 1].args[0] : undefined
        }

        // Puts focus on the other window without the Shelf closing for it.
        function leaveShelfUnfocused() {
            shelf.keepOpen = true
            other.requestActivate()
            tryVerify(() => other.active && !shelf.active)
        }

        function rowIds() {
            return shelf.historyRows.map(row => row.clip ? row.clip.id : "#" + row.heading)
        }

        function test_pinned_then_recent() {
            compare(rowIds(), ["#Pinned", "p1", "p2", "p3", "#Recent", "r1", "r2", "r3"])
            verify(shelf.canReorder)
        }

        // A clip says where it came from, or where this PC sent it (#1280).
        function test_a_clip_says_where_it_came_from() {
            compare(shelf.clipSource(root.clip("a", "x")), "From Pixel")
            compare(shelf.clipSource(root.clip("b", "x", { incoming: false, deviceName: "Pixel, Laptop" })),
                    "Sent to Pixel, Laptop")
            compare(shelf.clipSource(root.clip("c", "x", { incoming: false, deviceName: "" })), "From this PC")
            compare(shelf.clipSource(root.clip("d", "x", { deviceName: "" })), "From phone")
            // What's on the clipboard now, shown while history is empty.
            compare(shelf.clipSource(root.clip("", "x", { incoming: undefined, deviceName: "This PC" })), "")
            const details = root.findAll(shelf.contentItem, item => item.visible && typeof item.text === "string"
                                         && item.text.indexOf("From Pixel") === 0)
            verify(details.length > 0, "the row shows it")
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

        function test_clear_history_only_confirms_full_clear() {
            const button = root.buttons(shelf.contentItem, "Clear history")[0]
            verify(button)
            button.clicked()
            const menu = findChild(shelf, "shelfClearMenu")
            verify(menu.opened)
            menu.chosen("15")
            compare(root.calls("clearRange")[0].args, [15])
            menu.close()
            button.clicked()
            menu.chosen("all")
            menu.close()
            compare(root.calls("clearAll").length, 0)
            compare(root.calls("clearUnpinned").length, 0)
            const confirm = root.buttons(shelf.contentItem, "Clear all history")
            compare(confirm.length, 1)
            confirm[0].clicked()
            // Pinned clips stay unless asked (#1303).
            compare(root.calls("clearUnpinned").length, 1)
            compare(root.calls("clearAll").length, 0)
        }

        function test_clear_all_removes_pins_only_when_ticked() {
            const button = root.buttons(shelf.contentItem, "Clear history")[0]
            const menu = findChild(shelf, "shelfClearMenu")
            const removePinned = findChild(shelf, "shelfClearRemovePinned")
            verify(removePinned)
            button.clicked()
            menu.chosen("all")
            menu.close()
            verify(!removePinned.selected, "off by default")
            removePinned.clicked()
            verify(removePinned.selected)
            root.buttons(shelf.contentItem, "Clear all history")[0].clicked()
            compare(root.calls("clearAll").length, 1)
            compare(root.calls("clearUnpinned").length, 0)
            // It's off again the next time it asks.
            button.clicked()
            menu.chosen("all")
            menu.close()
            verify(!removePinned.selected)
        }

        function test_incognito_toggle_indicates_when_recording_paused() {
            const button = findChild(shelf, "shelfIncognito")
            const notice = findChild(shelf, "shelfIncognitoNotice")
            verify(!notice.visible)
            button.clicked()
            verify(notice.visible)
            verify(JSON.parse(AppController.clipboardHistoryPolicy).incognito)
            button.clicked()
            verify(!notice.visible)
        }

        function test_geometry_is_clamped_to_current_work_area() {
            compare(shelf.clampGeometry([9000, -9000, 1000, 120], [100, 50, 700, 550]),
                    [100, 50, 700, 420])
            if (shelf.compositorPlacesWindow)
                return
            Preferences.shelfGeometry = "[200,100,540,700]"
            shelf.restoreGeometry()
            compare([shelf.x, shelf.y, shelf.width, shelf.height], [200, 100, 540, 700])
        }

        function test_close_after_copy_requires_success_and_unpinned_shelf() {
            Preferences.shelfControls = '{"closeOnCopy":true}'
            shelf.copyHistoryClip("r1")
            compare(root.calls("closeShelf").length, 0)

            shelf.keepOpen = false
            AppController.shelfCopySucceeds = false
            shelf.copyHistoryClip("r1")
            compare(root.calls("closeShelf").length, 0)

            AppController.shelfCopySucceeds = true
            shelf.copyHistoryClip("r1")
            compare(root.calls("closeShelf").length, 1)
        }

        function test_edge_opened_shelf_respects_pin() {
            shelf.edgeZone = Qt.rect(1916, 380, 4, 200)
            // Opened by hover, it never took focus.
            shelf.wasActive = false
            verify(!shelf.edgeCanDismiss)
            shelf.keepOpen = false
            verify(shelf.edgeCanDismiss)
            // Clicked into to type: the pointer leaving no longer closes it.
            shelf.wasActive = true
            verify(!shelf.edgeCanDismiss)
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

        function test_opening_the_shelf_puts_typing_in_search() {
            const field = root.findAll(shelf.contentItem, item => item.objectName === "shelfSearch")[0]
            tryVerify(() => field.activeFocus)
        }

        function test_opens_without_focus_over_a_full_screen_app() {
            loader.active = false
            AppController.shelfCalls = []
            AppController.shelfNoActivate = true
            loader.active = true
            tryVerify(() => loader.item && loader.item.visible)
            verify(shelf.noActivate)
            verify(shelf.flags & Qt.WindowDoesNotAcceptFocus)
            leaveShelfUnfocused()
            wait(50)
            verify(lastWatch() !== true)

            // Not pinned open: a click outside it closes it.
            shelf.keepOpen = false
            tryVerify(() => lastWatch() === true)
            shelf.keepOpen = true
            tryVerify(() => lastWatch() === false)
            shelf.keepOpen = false
            tryVerify(() => lastWatch() === true)

            // A press in search takes focus, so losing it closes the Shelf again.
            const focusArea = root.findAll(shelf.contentItem, item => item.objectName === "shelfSearchFocus")[0]
            verify(focusArea && focusArea.enabled)
            shelf.promote()
            verify(!shelf.noActivate)
            verify(!(shelf.flags & Qt.WindowDoesNotAcceptFocus))
            verify(!focusArea.enabled)
            tryVerify(() => lastWatch() === false)
            compare(root.calls("closeShelf").length, 0)
        }

        function test_refused_focus_falls_back_to_watching_clicks() {
            // It had focus once: losing it closes the Shelf, nothing to watch.
            leaveShelfUnfocused()
            shelf.checkActivation()
            verify(!shelf.focusRefused)

            // Windows never gave it focus.
            shelf.wasActive = false
            shelf.checkActivation()
            verify(shelf.focusRefused)
            wait(50)
            verify(lastWatch() !== true)
            shelf.keepOpen = false
            tryVerify(() => lastWatch() === true)
            compare(root.calls("closeShelf").length, 0)

            // Focus arrives after all: the watch stops, and click-away works as usual.
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            tryVerify(() => lastWatch() === false)
            other.requestActivate()
            tryVerify(() => root.calls("closeShelf").length === 1)
        }

        function test_focused_shelf_never_watches() {
            shelf.keepOpen = false
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            shelf.checkActivation()
            verify(!shelf.focusRefused)
            verify(!shelf.watchOutside)
            wait(50)
            compare(root.calls("watchOutside").length, 0)
        }

        // Dragging a file in from Explorer starts with a press there, which takes
        // focus from the Shelf. It waits for that press to let go: a drop on it
        // keeps it open, a press that ends anywhere else closes it (#1324).
        function test_a_press_away_waits_to_see_where_it_lets_go() {
            shelf.keepOpen = false
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            AppController.pointerHeld = true
            other.requestActivate()
            tryVerify(() => shelf.heldAway)
            wait(150)
            compare(root.calls("closeShelf").length, 0)
            verify(!shelf.watchOutside)

            shelf.acceptDrop(["file:///C:/Users/me/photo.jpg"], "")
            AppController.pointerHeld = false
            tryVerify(() => !shelf.heldAway)
            wait(100)
            compare(root.calls("closeShelf").length, 0)
            verify(shelf.undoPending, "the drop is on its way, with Undo")
            // Open without focus now, so a click outside it closes it.
            tryVerify(() => lastWatch() === true)
            AppController.shelfPressedAway()
            tryVerify(() => root.calls("closeShelf").length === 1)
        }

        function test_a_press_away_that_drops_nothing_closes_on_release() {
            shelf.keepOpen = false
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            AppController.pointerHeld = true
            other.requestActivate()
            tryVerify(() => shelf.heldAway)
            wait(100)
            compare(root.calls("closeShelf").length, 0)
            AppController.pointerHeld = false
            tryVerify(() => root.calls("closeShelf").length === 1)
        }

        // Without focus (over a full-screen app) a press outside comes from the
        // mouse watch, and waits the same way.
        function test_a_watched_press_outside_waits_for_release_too() {
            loader.active = false
            AppController.shelfCalls = []
            AppController.shelfNoActivate = true
            loader.active = true
            tryVerify(() => loader.item && loader.item.visible)
            leaveShelfUnfocused()
            shelf.keepOpen = false
            tryVerify(() => lastWatch() === true)

            AppController.pointerHeld = true
            AppController.shelfPressedAway()
            verify(shelf.heldAway)
            tryVerify(() => lastWatch() === false)
            wait(100)
            compare(root.calls("closeShelf").length, 0)
            AppController.pointerHeld = false
            tryVerify(() => root.calls("closeShelf").length === 1)
        }

        // Turning off the device label hides it under clips while keeping the time (#1280).
        function test_device_label_setting_hides_device_but_keeps_time() {
            const expectedTime = new Date(1765000000 * 1000).toLocaleString(Qt.locale(), Locale.ShortFormat)
            verify(shelf.showClipDevice, "shown by default")
            let details = root.findAll(shelf.contentItem, item => item.objectName === "shelfClipDetails" && item.visible)
            compare(details.length, 6)
            verify(details.every(item => item.text.indexOf("From Pixel") === 0 && item.text.indexOf(expectedTime) >= 0))

            Preferences.shelfControls = '{"showClipDevice":false}'
            verify(!shelf.showClipDevice)
            details = root.findAll(shelf.contentItem, item => item.objectName === "shelfClipDetails" && item.visible)
            compare(details.length, 6, "timestamp keeps every row visible")
            for (let i = 0; i < details.length; i++)
                compare(details[i].text, expectedTime)

            const field = root.findAll(shelf.contentItem, item => item.objectName === "shelfSearch")[0]
            field.text = "Pixel"
            compare(shelf.historyRows.length, 0, "hidden device names don't match search")
            Preferences.shelfControls = '{"showClipDevice":true}'
            verify(shelf.historyRows.length > 0)
            field.text = ""
        }

        // The configured delay maps to milliseconds; 0 (default) closes immediately (#1344).
        function test_auto_close_delay_reads_configured_seconds() {
            compare(shelf.autoCloseMs, 0)
            const offered = [0, 5, 15, 30, 60, 300, 900]
            for (let i = 0; i < offered.length; i++) {
                Preferences.shelfControls = JSON.stringify({ autoCloseSeconds: offered[i] })
                compare(shelf.autoCloseMs, offered[i] * 1000)
            }
        }

        // During the auto-close delay the Shelf stays open and usable; coming back cancels it (#1344).
        function test_auto_close_delay_waits_and_cancels_when_returning() {
            shelf.keepOpen = false
            shelf.autoCloseMs = 150
            shelf.requestActivate()
            tryVerify(() => shelf.active)

            other.requestActivate()
            tryVerify(() => other.active && !shelf.active)
            tryVerify(() => shelf.autoClosePending)
            compare(root.calls("closeShelf").length, 0, "stays open during the delay")

            // Returning focus cancels the countdown.
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            verify(!shelf.autoClosePending)
            wait(220)
            compare(root.calls("closeShelf").length, 0)

            // Leaving again restarts it and closes once it runs out.
            other.requestActivate()
            tryVerify(() => other.active && !shelf.active)
            tryVerify(() => shelf.autoClosePending)
            tryVerify(() => root.calls("closeShelf").length === 1, 1000)
        }

        function test_focus_lost_during_native_drag_closes_after_drag() {
            shelf.keepOpen = false
            shelf.nativeDragActive = true
            other.requestActivate()
            tryVerify(() => other.active && !shelf.active)
            compare(root.calls("closeShelf").length, 0)
            shelf.nativeDragActive = false
            tryVerify(() => root.calls("closeShelf").length === 1)
        }

        function test_cancelled_hover_drag_keeps_the_close_delay() {
            const drag = Qt.createQmlObject('import QtQuick; Item { x: 30; y: 30; width: 5; height: 5 }',
                                           shelf.contentItem)
            shelf.keepOpen = false
            shelf.autoCloseMs = 150
            other.requestActivate()
            tryVerify(() => shelf.autoClosePending)
            drag.Drag.active = true
            tryVerify(() => drag.Drag.target !== null)
            wait(210)
            verify(shelf.autoClosePending)
            drag.Drag.cancel()
            tryVerify(() => root.calls("closeShelf").length === 1, 1000)
        }

        // A pinned Shelf ignores the auto-close delay, and pinning during a countdown cancels it (#1344).
        function test_pinned_shelf_ignores_auto_close_delay() {
            shelf.keepOpen = true
            shelf.autoCloseMs = 100
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            other.requestActivate()
            tryVerify(() => other.active && !shelf.active)
            wait(180)
            verify(!shelf.autoClosePending)
            compare(root.calls("closeShelf").length, 0)

            shelf.keepOpen = false
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            other.requestActivate()
            tryVerify(() => shelf.autoClosePending)
            shelf.keepOpen = true
            verify(!shelf.autoClosePending)
            wait(180)
            compare(root.calls("closeShelf").length, 0)
        }

        // Esc and the Close button still close the Shelf at once even with a long delay (#1344).
        function test_close_button_and_esc_close_immediately_during_delay() {
            shelf.keepOpen = false
            Preferences.shelfControls = '{"autoCloseSeconds":900}'
            compare(shelf.autoCloseMs, 900000)
            const closeBtn = findChild(shelf, "shelfClose")
            verify(closeBtn)
            closeBtn.clicked()
            compare(root.calls("closeShelf").length, 1)

            loader.active = false
            AppController.shelfCalls = []
            loader.active = true
            tryVerify(() => loader.item && loader.item.visible)
            shelf.keepOpen = false
            compare(shelf.autoCloseMs, 900000)
            const cancel = findChild(shelf, "shelfCancelShortcut")
            verify(cancel && cancel.enabled)
            cancel.activated()
            compare(root.calls("closeShelf").length, 1)
        }

        // Over a full-screen app (noActivate), clicking outside starts the delay without
        // restarting it on later outside clicks; interacting cancels it and resumes watching (#1344).
        function test_no_activate_shelf_uses_auto_close_delay() {
            loader.active = false
            AppController.shelfCalls = []
            AppController.shelfNoActivate = true
            loader.active = true
            tryVerify(() => loader.item && loader.item.visible)
            leaveShelfUnfocused()
            shelf.autoCloseMs = 150
            shelf.keepOpen = false
            tryVerify(() => lastWatch() === true)

            AppController.shelfPressedAway()
            verify(shelf.autoClosePending)
            tryVerify(() => lastWatch() === false, 500, "stops watching outside clicks during countdown")
            compare(root.calls("closeShelf").length, 0)

            // Using the Shelf cancels the countdown and resumes watching.
            shelf.copyHistoryClip("r1")
            verify(!shelf.autoClosePending)
            tryVerify(() => lastWatch() === true)
            wait(220)
            compare(root.calls("closeShelf").length, 0)

            // A later click outside runs the delay to completion.
            AppController.shelfPressedAway()
            verify(shelf.autoClosePending)
            tryVerify(() => root.calls("closeShelf").length === 1, 1000)
        }

        // External drags unwind pointer delivery via Qt.callLater before running the nested OS
        // drag loop, refuse re-entrant drags, and skip starting if the Shelf closes first (#1354).
        function test_native_drag_defers_past_pointer_delivery() {
            shelf.nativeDrag("clip", "r1", "a plain note")
            verify(shelf.nativeDragActive, "marks drag active before unwinding")
            compare(root.calls("startShelfDrag").length, 0, "does not enter OS drag synchronously")

            // A second drag queued while the first is pending is ignored.
            shelf.nativeDrag("clip", "r2", "https://example.com/page")
            tryVerify(() => root.calls("startShelfDrag").length === 1, 1000)
            compare(root.calls("startShelfDrag")[0].args, ["clip", "r1", "a plain note"])
            verify(!shelf.nativeDragActive, "clears active flag after drag ends")

            // Closing before the deferred callback runs cancels the drag cleanly.
            AppController.shelfCalls = []
            shelf.nativeDrag("file", "/tmp/a.txt", "a.txt")
            verify(shelf.nativeDragActive)
            shelf.dismiss()
            tryVerify(() => !shelf.nativeDragActive, 1000)
            compare(root.calls("startShelfDrag").length, 0)
        }

        // Double-clicking a clipboard history item copies it (text, link, image and live clip),
        // while single-clicking leaves it alone (#1285).
        function test_double_click_copies_clipboard_history_item() {
            const pinnedRow = root.named(shelf, "shelfClipPreview_p1")
            const textRow = root.named(shelf, "shelfClipPreview_r1")
            verify(pinnedRow && textRow)
            waitForRendering(textRow)

            // Single click does not copy (click a different row so the next double-click stays separate).
            mouseClick(pinnedRow)
            compare(root.calls("copyClip").length, 0)

            // Double-click copies a text clip.
            doubleTap(textRow)
            compare(root.calls("copyClip").map(call => call.args), [["r1"]])

            // Filter to images so the image clip sits at the top of the viewport, then double-click it.
            shelf.filter = "images"
            const imageRow = root.named(shelf, "shelfClipPreview_r3")
            verify(imageRow)
            waitForRendering(imageRow)
            doubleTap(imageRow)
            compare(root.calls("copyClip").map(call => call.args), [["r1"], ["r3"]])

            // Respects closeOnCopy when the Shelf is not pinned open.
            shelf.filter = "all"
            const closeRow = root.named(shelf, "shelfClipPreview_p1")
            verify(closeRow)
            waitForRendering(closeRow)
            Preferences.shelfControls = '{"closeOnCopy":true}'
            shelf.keepOpen = false
            doubleTap(closeRow)
            compare(root.calls("closeShelf").length, 1)

            // With history empty, double-clicking the live clipboard item copies it too.
            loader.active = false
            AppController.shelfCalls = []
            Preferences.shelfControls = "{}"
            AppController.clipboardHistory = "[]"
            const live = JSON.parse(root.shelfJson("d1"))
            live.currentClip = { id: "", kind: "text", text: "live clip", imageDataUrl: "", deviceName: "This PC" }
            AppController.shelfItems = JSON.stringify(live)
            loader.active = true
            tryVerify(() => loader.item && loader.item.visible)
            shelf.keepOpen = true
            const liveRow = root.named(shelf, "shelfClipPreview_live")
            verify(liveRow)
            waitForRendering(liveRow)
            doubleTap(liveRow)
            compare(root.calls("activateShelfItem").map(call => call.args), [["clip", "copy", ""]])
        }

        // The active filter pill has a clear selected look on every theme (#1296).
        function test_active_filter_pill_shows_selected_state_across_themes() {
            const allChip = root.named(shelf, "shelfFilterChip_all")
            const textChip = root.named(shelf, "shelfFilterChip_text")
            verify(allChip && textChip)

            const cases = [
                { theme: "bloom", mode: "light", seed: "honey" },
                { theme: "bloom", mode: "dark", seed: "honey" },
                { theme: "bloom", mode: "light", seed: "black" },
                { theme: "bloom", mode: "dark", seed: "black" },
                { theme: "hive", mode: "light", seed: "" },
                { theme: "hive", mode: "dark", seed: "" },
                { theme: "fluent", mode: "light", seed: "" },
                { theme: "fluent", mode: "dark", seed: "" },
                { theme: "graphite", mode: "light", seed: "" },
                { theme: "graphite", mode: "dark", seed: "" },
                { theme: "glass", mode: "dark", seed: "" }
            ]
            for (const c of cases) {
                Preferences.theme = c.theme
                Preferences.colorMode = c.mode
                Preferences.seed = c.seed
                shelf.filter = "all"
                verify(allChip.selected && !textChip.selected)
                verify(!Qt.colorEqual(allChip.color, textChip.color),
                    c.theme + " " + c.mode + " " + c.seed + ": selected chip fill differs from unselected")
                if (c.theme !== "glass") {
                    verify(allChip.border.width > 0,
                        c.theme + " " + c.mode + ": selected chip has a visible border")
                }

                // Clicking another filter pill moves the selected look to it.
                textChip.clicked()
                compare(shelf.filter, "text")
                verify(textChip.selected && !allChip.selected)
                verify(!Qt.colorEqual(textChip.color, allChip.color))
            }
        }

        // Switching filters diffs the ListModel incrementally instead of rebuilding
        // matching delegates, and switching to Files keeps the history delegates warm (#1391).
        function test_filter_switching_keeps_matching_delegates() {
            const list = root.named(shelf, "shelfHistoryList")
            verify(list)
            function delegateFor(clipId) {
                for (let i = 0; i < list.count; i++) {
                    const item = list.itemAtIndex(i)
                    if (item && item.clipId === clipId)
                        return item
                }
                return null
            }

            const p1Before = delegateFor("p1")
            const r1Before = delegateFor("r1")
            const r3Before = delegateFor("r3")
            verify(p1Before && r1Before && r3Before)

            // All -> Text: pinned and plain-text delegates stay the exact same objects.
            shelf.filter = "text"
            compare(delegateFor("p1"), p1Before)
            compare(delegateFor("r1"), r1Before)

            // Text -> All: those delegates are still kept while link/image rows re-enter.
            shelf.filter = "all"
            compare(delegateFor("p1"), p1Before)
            compare(delegateFor("r1"), r1Before)
            const r3AfterReturn = delegateFor("r3")
            verify(r3AfterReturn)

            // All -> Images: the image delegate stays the exact same object.
            shelf.filter = "images"
            compare(delegateFor("r3"), r3AfterReturn)

            // Back to All, then Files -> All: switching to Files keeps every delegate intact.
            shelf.filter = "all"
            const p1BeforeFiles = delegateFor("p1")
            const r1BeforeFiles = delegateFor("r1")
            const r3BeforeFiles = delegateFor("r3")
            verify(p1BeforeFiles && r1BeforeFiles && r3BeforeFiles)
            shelf.filter = "files"
            shelf.filter = "all"
            compare(delegateFor("p1"), p1BeforeFiles)
            compare(delegateFor("r1"), r1BeforeFiles)
            compare(delegateFor("r3"), r3BeforeFiles)
        }

        // A new clip inserts one row without rebuilding existing delegates (#1391).
        function test_new_clip_inserts_one_row_without_rebuilding_delegates() {
            const list = root.named(shelf, "shelfHistoryList")
            verify(list)
            function delegateFor(clipId) {
                for (let i = 0; i < list.count; i++) {
                    const item = list.itemAtIndex(i)
                    if (item && item.clipId === clipId)
                        return item
                }
                return null
            }

            const p1Before = delegateFor("p1")
            const r1Before = delegateFor("r1")
            verify(p1Before && r1Before)

            AppController.clipboardHistory = JSON.stringify([
                root.clip("p1", "first pin", { pinned: true }),
                root.clip("p2", "second pin", { pinned: true }),
                root.clip("p3", "third pin", { pinned: true }),
                root.clip("r0", "brand new clip"),
                root.clip("r1", "a plain note"),
                root.clip("r2", "https://example.com/page"),
                root.clip("r3", "", { kind: "image" })
            ])

            verify(delegateFor("r0"))
            compare(delegateFor("p1"), p1Before)
            compare(delegateFor("r1"), r1Before)
        }

        // The Shelf list is a virtualized ListView and image thumbnails bound sourceSize (#1391).
        function test_history_list_is_virtualized_for_large_mixed_history() {
            const list = root.named(shelf, "shelfHistoryList")
            verify(list && typeof list.itemAtIndex === "function", "history uses a ListView")

            const mixed = []
            for (let i = 0; i < 120; i++) {
                if (i % 4 === 0) {
                    mixed.push(root.clip("img_" + i, "", {
                        kind: "image",
                        clipType: "images",
                        thumbUrl: ""
                    }))
                } else if (i % 4 === 1) {
                    mixed.push(root.clip("lnk_" + i, "https://example.com/" + i, {
                        clipType: "links",
                        preview: "https://example.com/" + i
                    }))
                } else {
                    mixed.push(root.clip("txt_" + i, "Clip #" + i + " truncated preview", {
                        clipType: "text",
                        preview: "Clip #" + i + " truncated preview",
                        truncated: true
                    }))
                }
            }
            AppController.clipboardHistory = JSON.stringify(mixed)
            compare(list.count, 121) // #Recent heading + 120 items

            const instantiated = root.findAll(list, item => item.objectName.indexOf("shelfClipPreview_") === 0)
            verify(instantiated.length > 0 && instantiated.length < 40,
                "virtualized ListView creates only visible + cached delegates, got " + instantiated.length)

            const thumbs = root.findAll(list, item => item.objectName === "shelfClipThumb")
            verify(thumbs.length > 0, "image delegates include bounded thumbnail items")
            for (let i = 0; i < thumbs.length; i++) {
                verify(thumbs[i].sourceSize.width > 0 && thumbs[i].sourceSize.width <= 240)
                verify(thumbs[i].sourceSize.height > 0 && thumbs[i].sourceSize.height <= 240)
            }
        }

        // Hiding and reopening a warm Shelf resets transient filters, search and pin state (#1391).
        function test_warm_hide_and_reopen_resets_transient_state() {
            const field = root.named(shelf, "shelfSearch")
            verify(field)
            shelf.filter = "images"
            field.text = "screenshot"
            shelf.keepOpen = true

            shelf.hideForReuse()
            verify(!shelf.visible)
            verify(shelf.closing)

            shelf.prepareReopen(Qt.rect(0, 0, 0, 0), false)
            verify(shelf.visible)
            verify(!shelf.closing)
            compare(shelf.filter, "all")
            compare(field.text, "")
            verify(!shelf.keepOpen)
            shelf.keepOpen = true
        }
    }
}
