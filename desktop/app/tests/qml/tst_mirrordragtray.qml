// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Dragging files out of a mirror window onto the PC (D845): the tray lists
// what the phone allows, brings a tile over when it's pressed or the pointer
// rests on it, starts the drag once it's here (even while still held), and
// the chip offers a file the phone just shared.
Item {
    id: root
    width: 600
    height: 700

    MirrorDragTray {
        id: tray
        anchors.fill: parent
        mirrorKey: "phone/0"
        deviceId: "phone"
        deviceName: "Pixel"
    }

    TestCase {
        name: "MirrorDragTray"
        when: windowShown

        function find(item, name) {
            if (!item)
                return null
            if (item.objectName === name)
                return item
            const kids = item.children || []
            for (let i = 0; i < kids.length; ++i) {
                const found = find(kids[i], name)
                if (found)
                    return found
            }
            // A ListView's delegates sit in its contentItem.
            if (item.contentItem && item.contentItem !== item)
                return find(item.contentItem, name)
            return null
        }
        function findBy(item, pred) {
            if (!item)
                return null
            if (pred(item))
                return item
            const kids = item.children || []
            for (let i = 0; i < kids.length; ++i) {
                const found = findBy(kids[i], pred)
                if (found)
                    return found
            }
            return null
        }
        function tile(key) { return find(tray, "tile:" + key) }
        function face(key) { return find(tile(key), "face") }
        function has(call) { return MirrorDrag.calls.indexOf(call) >= 0 }
        // The card fades in, and its tiles and buttons only exist (or show)
        // once it's visible.
        function openTray() {
            tray.open()
            tryVerify(() => find(tray, "dragTrayCard").opacity === 1)
        }

        function init() {
            MirrorDrag.reset()
            tray.opened = false
            tray.seenSerial = -1
            tray.chipOn = false
            MirrorDrag.photos = JSON.stringify([
                { key: "photo:1", name: "IMG_1.jpg", size: "2.0 MB", video: false },
                { key: "photo:2", name: "VID_2.mp4", size: "40.0 MB", video: true }
            ])
            MirrorDrag.files = JSON.stringify([{ key: "file:Download/a.pdf", name: "a.pdf", size: "1 KB", video: false }])
            wait(20)
        }

        function test_opening_lists_the_phones_photos_and_closing_cancels() {
            tray.open()
            verify(tray.opened)
            verify(has("open:phone/0"))
            compare(tray.section, "photos", "nothing shared yet: its photos first")
            tryVerify(() => find(tray, "dragTrayCard").opacity === 1)
            verify(tile("photo:1") !== null)

            tray.close()
            verify(!tray.opened)
            verify(has("close:phone/0"))
        }

        function test_files_just_shared_come_first() {
            MirrorDrag.shared = JSON.stringify([{ key: "shared:C:/Downloads/b.zip", name: "b.zip", size: "3 KB", video: false }])
            openTray()
            compare(tray.section, "shared")
            verify(tile("shared:C:/Downloads/b.zip") !== null)
            compare(tray.phaseOf("shared:C:/Downloads/b.zip"), "ready", "it's on this PC already")
        }

        function test_sections_follow_what_the_phone_offers() {
            MirrorDrag.photosStatus = "unsupported"
            MirrorDrag.filesStatus = "off"
            const values = tray.sections.map(s => s.value)
            compare(values, ["shared", "files"], "an older phone keeps what it can do; one turned off says how to allow it")
            tray.open()
            compare(tray.section, "shared", "no photos to open on")
            tray.section = "files"
            wait(20)
            compare(find(tray, "dragTrayMessage").text,
                    "Allow this PC to browse files in the NectarLink app on the phone, then try again.")
        }

        function test_a_failed_listing_can_be_tried_again() {
            MirrorDrag.photosStatus = "failed"
            openTray()
            compare(find(tray, "dragTrayMessage").text, "Couldn't list them.")
            const again = findBy(tray, i => i.text === "Try again" && i.clicked !== undefined)
            verify(again && again.visible)
            again.clicked()
            verify(has("reload:"))
        }

        function test_another_window_takes_the_tray() {
            tray.open()
            MirrorDrag.windowKey = "phone/7"
            verify(!tray.opened, "one tray at a time")
        }

        function test_pressing_a_tile_brings_it_over() {
            tray.open()
            tryVerify(() => face("photo:1") !== null)
            mousePress(face("photo:1"), 20, 20)
            verify(has("prepare:photo:1"))
            mouseRelease(face("photo:1"), 20, 20)
            verify(!has("startDrag:photo:1"), "a click alone drags nothing")
        }

        function test_a_ready_tile_drags_at_once() {
            MirrorDrag.states = JSON.stringify({ "photo:1": { state: "ready", progress: 1, why: "" } })
            tray.open()
            tryVerify(() => face("photo:1") !== null)
            const f = face("photo:1")
            let draggingThen = false
            MirrorDrag.duringDrag = () => { draggingThen = tray.dragging }
            mousePress(f, 20, 20)
            verify(!has("prepare:photo:1"), "here already")
            mouseMove(f, 50, 50, -1, Qt.LeftButton)
            tryVerify(() => has("startDrag:photo:1"))
            verify(draggingThen, "the window takes no drop while its own file is dragged")
            verify(!tray.dragging)
            mouseRelease(f, 50, 50)
        }

        function test_a_held_tile_drags_once_it_arrives() {
            tray.open()
            tryVerify(() => face("photo:2") !== null)
            const f = face("photo:2")
            mousePress(f, 20, 20)
            MirrorDrag.states = JSON.stringify({ "photo:2": { state: "getting", progress: 0.4, why: "" } })
            mouseMove(f, 50, 50, -1, Qt.LeftButton)
            wait(50)
            verify(!has("startDrag:photo:2"), "nothing to drag yet")
            const fill = find(tile("photo:2"), "progressFill")
            tryVerify(() => fill.width > 0, 1000, "how far along shows on the tile")

            MirrorDrag.states = JSON.stringify({ "photo:2": { state: "ready", progress: 1, why: "" } })
            tryVerify(() => has("startDrag:photo:2"), 1000, "the drag starts under the pointer")
            mouseRelease(f, 50, 50)
        }

        function test_letting_go_before_it_arrives_starts_no_drag() {
            tray.open()
            tryVerify(() => face("photo:2") !== null)
            const f = face("photo:2")
            mousePress(f, 20, 20)
            mouseMove(f, 50, 50, -1, Qt.LeftButton)
            mouseRelease(f, 50, 50)
            MirrorDrag.states = JSON.stringify({ "photo:2": { state: "ready", progress: 1, why: "" } })
            wait(50)
            verify(!has("startDrag:photo:2"))
        }

        function test_resting_on_a_tile_brings_a_small_one_over() {
            tray.open()
            tryVerify(() => face("photo:1") !== null)
            // From outside the tile, so the pointer arrives on it.
            mouseMove(root, root.width - 5, 5)
            wait(20)
            mouseMove(face("photo:1"), 30, 30)
            tryVerify(() => has("prefetch:photo:1"), 1000)
            mouseMove(root, root.width - 5, 5)
        }

        function test_a_problem_shows_under_the_tiles() {
            tray.open()
            MirrorDrag.states = JSON.stringify({ "photo:1": { state: "failed", progress: 0, why: "That file is gone from the phone." } })
            MirrorDrag.problem = "That file is gone from the phone."
            wait(20)
            compare(find(tray, "dragTrayFooter").text, "That file is gone from the phone.")
            compare(tray.phaseOf("photo:1"), "failed")
        }

        function test_the_chip_offers_a_file_just_shared() {
            const key = "shared:C:/Downloads/IMG_9.jpg"
            MirrorDrag.shared = JSON.stringify([{ key: key, name: "IMG_9.jpg", size: "1.0 MB", video: false }])
            MirrorDrag.arrivals = JSON.stringify({ phone: { key: key, name: "IMG_9.jpg", thumb: "", serial: 3 } })
            const chip = find(tray, "dragTrayChip")
            tryVerify(() => chip.opacity === 1)
            verify(tray.chipShown)

            // Dragged onto the PC and dropped: the chip goes.
            mousePress(chip, 30, 26)
            mouseMove(chip, 80, 10, -1, Qt.LeftButton)
            tryVerify(() => has("startDrag:" + key))
            mouseRelease(chip, 80, 10)
            tryVerify(() => has("dismissArrival:phone"))
            verify(!tray.chipShown)
        }

        function test_clicking_the_chip_opens_the_tray_on_what_was_shared() {
            const key = "shared:C:/Downloads/a.pdf"
            MirrorDrag.shared = JSON.stringify([{ key: key, name: "a.pdf", size: "1 KB", video: false }])
            MirrorDrag.arrivals = JSON.stringify({ phone: { key: key, name: "a.pdf", thumb: "", serial: 4 } })
            const chip = find(tray, "dragTrayChip")
            tryVerify(() => chip.opacity === 1)
            mouseClick(chip, 30, 26)
            verify(tray.opened)
            compare(tray.section, "shared")
            verify(!tray.chipShown, "the tray shows it instead")
        }

        function test_a_chip_for_another_phone_stays_away() {
            MirrorDrag.arrivals = JSON.stringify({ other: { key: "shared:x", name: "x", thumb: "", serial: 5 } })
            wait(20)
            verify(!tray.chipShown)
        }
    }
}
