// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Home's phone picture keeps to one slot for every screen shape, so the
// name beside it always starts at the same place (#917), and what's drawn
// on its screen still fits.
Item {
    id: root
    width: 400
    height: 220

    PhoneFront {
        id: front
        slotHeight: 156
        battery: 64
        charging: true
        statusText: "~1h to full"
        cellBars: 3
        cellType: "5G"
        wifiBars: 2
    }

    TestCase {
        name: "PhoneFront"
        when: windowShown

        function screens() {
            return [
                { tag: "tall phone", screen: { aspect: 0.45 }, kind: "phone", aspect: 0.45 },
                { tag: "portrait tablet", screen: { aspect: 0.70 }, kind: "tablet", aspect: 0.70 },
                { tag: "square foldable", screen: { aspect: 1.0 }, kind: "phone", aspect: 1.0 },
                { tag: "unfolded foldable", screen: { aspect: 1.25 }, kind: "phone", aspect: 1.25 },
                { tag: "landscape tablet", screen: { aspect: 1.6 }, kind: "tablet", aspect: 1.6 },
                { tag: "widest allowed", screen: { aspect: 2.5 }, kind: "tablet", aspect: 2.5 },
                { tag: "unknown phone", screen: null, kind: "phone", aspect: 0.47 },
                { tag: "unknown tablet", screen: null, kind: "tablet", aspect: 0.70 }
            ]
        }

        function cleanup() {
            front.slotHeight = 156
        }

        function show(data) {
            front.screenData = data.screen
            front.kind = data.kind
            waitForRendering(front, 500)
        }

        function test_the_slot_is_the_same_for_every_screen_data() { return screens() }
        function test_the_slot_is_the_same_for_every_screen(data) {
            show(data)
            compare(front.width, Math.round(156 * 0.70))
            compare(front.height, 156)
        }

        function test_the_picture_fits_the_slot_by_its_bounding_side_data() { return screens() }
        function test_the_picture_fits_the_slot_by_its_bounding_side(data) {
            show(data)
            const art = front.art
            verify(art.width <= front.width, art.width + " wide in " + front.width)
            verify(art.height <= front.height, art.height + " tall in " + front.height)
            // One side fills the slot, and the shape is the screen's.
            verify(art.width === front.width || art.height === front.height)
            fuzzyCompare(art.width / art.height / data.aspect, 1, 0.02)
            // Centred in the slot.
            fuzzyCompare(art.x + art.width / 2, front.width / 2, 0.51)
            fuzzyCompare(art.y + art.height / 2, front.height / 2, 0.51)
        }

        function test_the_screen_content_stays_on_the_screen_data() { return screens() }
        function test_the_screen_content_stays_on_the_screen(data) {
            show(data)
            const art = front.art
            const ring = front.batteryWidget
            const top = ring.mapToItem(art, 0, 0)
            const bottom = ring.mapToItem(art, ring.width, ring.height)
            const bar = front.statusBar
            // Below the status bar, above the bottom of the screen.
            verify(top.y >= bar.y + bar.height - 1, "ring top " + top.y + " under the status bar at " + (bar.y + bar.height))
            verify(bottom.y <= art.height - art.bezel, "ring bottom " + bottom.y + " in a screen " + art.height + " tall")
            verify(top.x >= art.bezel && bottom.x <= art.width - art.bezel, "ring " + top.x + ".." + bottom.x)
            verify(bar.x >= art.bezel && bar.x + bar.width <= art.width - art.bezel)
        }

        function test_a_tall_screen_draws_as_before() {
            show({ screen: { aspect: 0.45 }, kind: "phone" })
            compare(front.art.height, 156)
            compare(front.art.width, Math.round(156 * 0.45))
            compare(front.batteryWidget.scale, 1)
            // The charging pill shows under the ring.
            verify(front.batteryWidget.labelFits)
        }

        function test_a_wide_screen_keeps_the_ring_and_drops_the_pill() {
            show({ screen: { aspect: 1.6 }, kind: "tablet" })
            verify(front.art.height < 156)
            verify(!front.batteryWidget.labelFits)
            verify(front.batteryWidget.ringFits)
            verify(front.batteryWidget.scale < 1 && front.batteryWidget.scale >= 0.5, front.batteryWidget.scale)
        }

        function test_the_widest_screen_shows_the_level_without_the_ring() {
            show({ screen: { aspect: 2.5 }, kind: "tablet" })
            verify(!front.batteryWidget.ringFits)
            verify(front.batteryWidget.visible)
        }

        function test_a_measured_cutout_is_drawn_inside_the_screen() {
            show({ screen: { aspect: 1.6, cutouts: [{ x: 0.48, y: 0.01, w: 0.04, h: 0.05 }] }, kind: "tablet" })
            verify(front.art.cutoutSvg.length > 0)
        }

        // A round camera as the phone reports it on Android 12 and later: its
        // box from the screen's top edge down (as some Honor and Huawei phones
        // do), and the real outline as a sampled path.
        function camera(centerY, radius) {
            const pts = []
            for (let i = 0; i < 20; i++) {
                const a = i / 20 * Math.PI * 2
                pts.push((0.5 + radius * 2.2 * Math.cos(a)).toFixed(4) + " "
                    + (centerY + radius * Math.sin(a)).toFixed(4))
            }
            return {
                aspect: 0.45,
                cutouts: [{ x: 0.5 - radius * 2.2, y: 0, w: radius * 4.4, h: centerY + radius }],
                cutout_path: "M " + pts.join(" L ") + " Z"
            }
        }

        function barCenter() {
            return front.statusBar.y + front.statusBar.height / 2
        }

        function cameras() {
            const out = []
            for (const slot of [142, 156]) {
                out.push({ tag: "camera near the top, slot " + slot, slot: slot, y: 0.03, r: 0.012 })
                out.push({ tag: "camera lower down, slot " + slot, slot: slot, y: 0.06, r: 0.02 })
            }
            return out
        }

        function test_the_status_icons_sit_on_the_drawn_camera_data() { return cameras() }
        function test_the_status_icons_sit_on_the_drawn_camera(data) {
            front.slotHeight = data.slot
            show({ screen: camera(data.y, data.r), kind: "phone" })
            const art = front.art
            // The camera's drawn from the path, and the icons share its centre
            // line, not the middle of the padded box above it (#1273).
            verify(art.cutoutSvg.length > 0)
            fuzzyCompare(art.cameraCenterY, art.bezel + data.y * art.innerH, 0.05)
            fuzzyCompare(barCenter(), art.cameraCenterY, 0.05)
            // What's drawn stays on the screen: shrunk to fit above the line if
            // it must, never smaller than the floor.
            const bar = front.statusBar
            const half = bar.iconScale * bar.height / 2
            verify(barCenter() - half >= art.bezel + bar.topGap - 0.01, "icons' top " + (barCenter() - half))
            verify(bar.iconScale >= bar.minScale && bar.iconScale <= 1, bar.iconScale)
        }

        function test_a_camera_lower_down_keeps_the_icons_full_size() {
            show({ screen: camera(0.06, 0.02), kind: "phone" })
            compare(front.statusBar.iconScale, 1)
        }

        function test_a_camera_hugging_the_edge_stops_at_the_smallest_icons() {
            show({ screen: camera(0.008, 0.006), kind: "phone" })
            const bar = front.statusBar
            compare(bar.iconScale, bar.minScale)
            fuzzyCompare(barCenter(), front.art.bezel + bar.topGap + bar.minScale * bar.height / 2, 0.01)
        }

        function test_a_box_only_camera_lines_up_with_its_round_drawing() {
            // No path (before Android 12): the circle's drawn in the box's middle.
            show({ screen: { aspect: 0.45, cutouts: [{ x: 0.46, y: 0, w: 0.08, h: 0.06 }] }, kind: "phone" })
            const art = front.art
            fuzzyCompare(art.cameraCenterY, art.bezel + 0.03 * art.innerH, 0.05)
            fuzzyCompare(barCenter(), art.cameraCenterY, 0.05)
        }

        function test_an_unknown_screen_lines_up_with_the_dot() {
            show({ screen: null, kind: "phone" })
            // The dot is 5 tall, 4 below the screen's top edge.
            fuzzyCompare(barCenter(), front.art.bezel + 4 + 2.5, 0.01)
            compare(front.statusBar.iconScale, 1)
        }

        function test_the_camera_centre_comes_from_the_topmost_shape() {
            // A second shape low on the screen doesn't count, and an arc's or
            // V's end point counts as a point.
            compare(front.cutoutPathCenterY("M 0.4 0.9 L 0.6 0.9 L 0.5 0.95 Z M 0.45 0.02 L 0.55 0.02 L 0.5 0.06 Z"), 0.04)
            fuzzyCompare(front.cutoutPathCenterY("M 0.5 0.01 A 0.02 0.02 0 0 1 0.5 0.05 V 0.03 Z"), 0.03, 0.0001)
            compare(front.cutoutPathCenterY("M 0.4 0.5 L 0.6 0.5 L 0.5 0.6 Z"), -1)
            compare(front.cutoutPathCenterY(""), -1)
        }

        function test_a_camera_reported_as_a_box_is_drawn_round() {
            // Some phones report a round camera hole as a plain box (#1273).
            const boxes = front.cutoutPathBoxes("M 0.46 0.01 L 0.54 0.01 L 0.54 0.05 L 0.46 0.05 Z")
            compare(boxes.length, 1)
            fuzzyCompare(boxes[0].x, 0.46, 0.0001)
            fuzzyCompare(boxes[0].y, 0.01, 0.0001)
            fuzzyCompare(boxes[0].w, 0.08, 0.0001)
            fuzzyCompare(boxes[0].h, 0.04, 0.0001)
            // H and V count, and two boxes make two.
            compare(front.cutoutPathBoxes("M 0.1 0.01 H 0.2 V 0.05 H 0.1 Z M 0.8 0.01 H 0.9 V 0.05 H 0.8 Z").length, 2)
            // A real outline (an arc, a slanted line) is drawn as it is.
            compare(front.cutoutPathBoxes("M 0.5 0.01 A 0.02 0.02 0 0 1 0.5 0.05 Z"), null)
            compare(front.cutoutPathBoxes("M 0.4 0.01 L 0.6 0.01 L 0.5 0.05 Z"), null)
            compare(front.cutoutPathBoxes(""), null)
            // A small box away from the edge becomes one round camera in its
            // middle (a circle: four arcs), not a box.
            const svg = front.cutoutsToSvgPath([{ x: 0.46, y: 0.01, w: 0.08, h: 0.03 }], 100, 200, 0, 0)
            // 8 x 6 px: a dot 4.8 across, centred, so its top is at 2 + 0.6.
            compare(svg.split(" ")[2], "2.60")
            compare((svg.match(/A/g) || []).length, 4)
        }

        function test_phone_mockup_follows_pc_theme_including_monochrome() {
            Preferences.theme = "bloom"
            Preferences.colorMode = "dark"
            Preferences.seed = "black"
            front.accent = "#B7791F"
            waitForRendering(front, 500)
            verify(front.art.monochrome)
            compare(front.art.frameFill, Qt.color("#1B1D21"))
            compare(front.art.screenTop, Qt.color("#262930"))

            Preferences.seed = "ocean"
            waitForRendering(front, 500)
            verify(!front.art.monochrome)
            compare(front.art.seedColor, Theme.primary)

            Preferences.seed = "phone"
            waitForRendering(front, 500)
            compare(front.art.seedColor, Qt.color("#B7791F"))

            Preferences.seed = ""
            Preferences.colorMode = "light"
        }
    }
}
