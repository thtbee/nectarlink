// SPDX-License-Identifier: GPL-3.0-or-later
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

        function show(data) {
            front.screenData = data.screen
            front.kind = data.kind
            waitForRendering(front)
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

        function test_phone_mockup_follows_pc_theme_including_monochrome() {
            Preferences.theme = "bloom"
            Preferences.colorMode = "dark"
            Preferences.seed = "black"
            front.accent = "#B7791F"
            waitForRendering(front)
            verify(front.art.monochrome)
            compare(front.art.frameFill, Qt.color("#1B1D21"))
            compare(front.art.screenTop, Qt.color("#262930"))

            Preferences.seed = "ocean"
            waitForRendering(front)
            verify(!front.art.monochrome)
            compare(front.art.seedColor, Theme.primary)

            Preferences.seed = "phone"
            waitForRendering(front)
            compare(front.art.seedColor, Qt.color("#B7791F"))

            Preferences.seed = ""
            Preferences.colorMode = "light"
        }
    }
}
