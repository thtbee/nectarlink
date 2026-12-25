// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// WheelScroll smooths mouse-wheel notches, moves pixel and fine-grained wheel
// motion directly (gathered once a frame), leaves non-overflowing views
// untouched, and hands the wheel on to the view behind once its own view is at
// the end it's moving toward. It catches the wheel over the whole visible area,
// wherever the content starts, as in a list that runs from the bottom up.
Item {
    id: root
    width: 640
    height: 480

    Flickable {
        id: flick
        width: 300
        height: 200
        contentWidth: 300
        contentHeight: 2000
        clip: true
    }

    WheelScroll {
        id: scroller
        flick: flick
    }

    Flickable {
        id: shortFlick
        width: 300
        height: 200
        contentWidth: 300
        contentHeight: 120
        clip: true
    }

    WheelScroll {
        id: shortScroller
        flick: shortFlick
    }

    // A page with a smaller scroll area inside it, both scrolled by the wheel.
    Flickable {
        id: outer
        y: 240
        width: 300
        height: 200
        contentWidth: 300
        contentHeight: 1000
        clip: true

        Flickable {
            id: inner
            y: 120
            width: 300
            height: 100
            contentWidth: 300
            contentHeight: 400
            clip: true
        }

        WheelScroll {
            id: innerScroller
            flick: inner
        }
    }

    WheelScroll {
        id: outerScroller
        flick: outer
    }

    // Newest at the bottom, listed first, like a Messages conversation: its
    // rows sit above the content's origin.
    ListView {
        id: upList
        x: 320
        width: 300
        height: 200
        clip: true
        verticalLayoutDirection: ListView.BottomToTop
        boundsBehavior: Flickable.StopAtBounds
        model: 60
        delegate: Rectangle {
            required property int index
            width: upList.width
            height: 40
            color: index % 2 ? "#ddd" : "#eee"
        }
    }

    WheelScroll {
        id: upScroller
        flick: upList
    }

    // A short chat that sits at the bottom, by a wide top margin.
    Flickable {
        id: marginFlick
        x: 320
        y: 240
        width: 300
        height: 200
        contentWidth: 300
        contentHeight: 600
        topMargin: 150
        clip: true
    }

    WheelScroll {
        id: marginScroller
        flick: marginFlick
    }

    // Left with the system's settings, for the notch and the caps.
    Flickable {
        id: linesFlick
        width: 300
        height: 240
        contentWidth: 300
        contentHeight: 5000
        visible: false
    }

    WheelScroll {
        id: linesScroller
        flick: linesFlick
    }

    // Every place the main view is drawn at, while recording.
    property bool recording: false
    property var trail: []
    Connections {
        target: flick
        enabled: root.recording
        function onContentYChanged() { root.trail.push(flick.contentY) }
    }

    SignalSpy { id: movedSpy; target: scroller; signalName: "moved" }
    SignalSpy { id: settledSpy; target: scroller; signalName: "settled" }
    SignalSpy { id: upMovedSpy; target: upScroller; signalName: "moved" }
    SignalSpy { id: marginMovedSpy; target: marginScroller; signalName: "moved" }

    TestCase {
        name: "WheelScroll"
        when: windowShown

        property bool savedReduceMotion: false

        function initTestCase() {
            savedReduceMotion = Appearance.reduceMotion
        }

        function init() {
            scroller.stop()
            shortScroller.stop()
            innerScroller.stop()
            outerScroller.stop()
            upScroller.stop()
            marginScroller.stop()
            flick.contentHeight = 2000
            flick.contentY = 0
            shortFlick.contentY = 0
            outer.contentY = 0
            inner.contentY = 0
            upList.positionViewAtBeginning()
            marginFlick.contentY = -marginFlick.topMargin
            scroller.notch = 135
            scroller.maxAdvance = Infinity
            scroller.maxSpeed = 3000
            scroller.enabled = true
            Appearance.reduceMotion = false
            root.recording = false
            root.trail = []
            movedSpy.clear()
            settledSpy.clear()
            upMovedSpy.clear()
            marginMovedSpy.clear()
        }

        function cleanup() {
            scroller.stop()
            innerScroller.stop()
            outerScroller.stop()
            upScroller.stop()
            marginScroller.stop()
            root.recording = false
            Appearance.reduceMotion = savedReduceMotion
        }

        function onDevicePixel(y) {
            const d = y / scroller.devicePixel
            return Math.abs(d - Math.round(d)) < 1e-6
        }

        function test_notch_glides_smoothly_to_target() {
            verify(scroller.applyWheel(-120, 0))
            verify(scroller.active, "glide starts for a wheel notch")
            compare(movedSpy.count, 1)
            compare(scroller.targetY, 135)

            // A second rapid notch adds smoothly onto the target.
            verify(scroller.applyWheel(-120, 0))
            compare(scroller.targetY, 270)

            tryVerify(() => !scroller.active, 1500, "glide settles")
            compare(flick.contentY, 270)
            compare(settledSpy.count, 1)
        }

        // Each frame is stepped by hand here, at 60 Hz: no frame can come
        // between two calls in one test function.
        function test_notch_settles_like_the_system_on_whole_pixels() {
            verify(scroller.applyWheel(-120, 0))
            let frames = 0
            let last = flick.contentY
            while (scroller.active && frames < 100) {
                scroller.step(1 / 60)
                frames++
                verify(onDevicePixel(flick.contentY), "frame " + frames + " is on a whole device pixel: " + flick.contentY)
                verify(flick.contentY >= last, "never backs up")
                last = flick.contentY
                if (frames === 1)
                    verify(flick.contentY >= 30, "the first frame moves at once: " + flick.contentY)
            }
            compare(flick.contentY, 135)
            verify(frames >= 8, "glides rather than jumps: " + frames + " frames")
            verify(frames <= 18, "settles in about 300 ms, not a slow crawl: " + frames + " frames")
            compare(settledSpy.count, 1)
        }

        function test_a_fast_spin_is_capped_in_speed_and_distance() {
            scroller.maxAdvance = 400
            for (let i = 0; i < 10; i++)
                verify(scroller.applyWheel(-120, 0))
            compare(scroller.targetY, 400, "ten notches queue no further than maxAdvance")
            scroller.step(1 / 60)
            verify(flick.contentY <= 3000 / 60 + scroller.devicePixel, "one frame moves no more than the top speed allows: " + flick.contentY)
            verify(flick.contentY > 0)
            // A long frame is capped too.
            const before = flick.contentY
            scroller.step(0.05)
            verify(flick.contentY - before <= 3000 * 0.05 + scroller.devicePixel)
        }

        function test_reduce_motion_jumps_without_glide() {
            Appearance.reduceMotion = true
            verify(scroller.applyWheel(-120, 0))
            verify(!scroller.active, "no animation when reduceMotion is on")
            compare(flick.contentY, 135)
            compare(movedSpy.count, 1)
            compare(settledSpy.count, 1)
        }

        function test_pixel_delta_moves_verbatim() {
            verify(scroller.applyWheel(0, -48))
            verify(scroller.active)
            tryCompare(flick, "contentY", 48, 500, "on the next frame")
            tryVerify(() => !scroller.active, 600, "rest timer settles pixel stream")
            compare(settledSpy.count, 1)
        }

        // A precision touchpad sends several events between frames: they are
        // applied together, once, so the view moves evenly.
        function test_touchpad_deltas_are_applied_once_a_frame() {
            root.recording = true
            verify(scroller.applyWheel(-12, 0))
            verify(scroller.applyWheel(-12, 0))
            verify(scroller.applyWheel(-12, 0))
            compare(flick.contentY, 0, "nothing is drawn between frames")
            fuzzyCompare(scroller.targetY, 40.5, 0.001, "the three are gathered exactly")
            tryVerify(() => flick.contentY > 0, 500)
            compare(root.trail.length, 1, "one move for the three events")
            verify(Math.abs(flick.contentY - 40.5) <= scroller.devicePixel / 2 + 0.001)
            verify(onDevicePixel(flick.contentY))
        }

        // Slow touchpad motion, less than a pixel a frame, still adds up.
        function test_slow_touchpad_motion_is_not_lost_to_rounding() {
            for (let i = 0; i < 8; i++) {
                verify(scroller.applyWheel(-1, 0))
                scroller.step(1 / 60)
            }
            fuzzyCompare(scroller.targetY, 9, 0.001)
            verify(Math.abs(flick.contentY - 9) <= scroller.devicePixel / 2 + 0.001, "at " + flick.contentY)
        }

        function test_jump_during_a_stream_is_not_undone() {
            verify(scroller.applyWheel(0, -30))
            scroller.step(1 / 60)
            compare(flick.contentY, 30)
            flick.contentY = 500
            verify(scroller.applyWheel(0, -30))
            verify(scroller.active, "still in the stream")
            scroller.step(1 / 60)
            compare(flick.contentY, 530, "carries on from where the view was put")
        }

        function test_external_jump_cancels_glide_and_settles() {
            verify(scroller.applyWheel(-120, 0))
            verify(scroller.active)
            // Simulate dragging ScrollRail or jumping via search.
            flick.contentY = 600
            tryVerify(() => !scroller.active, 600, "external jump stops glide")
            compare(flick.contentY, 600, "glide does not pull back from external jump")
            compare(settledSpy.count, 1, "a glide cut short still settles")
        }

        function test_stop_settles_only_when_moving() {
            scroller.stop()
            compare(settledSpy.count, 0, "nothing to settle at rest")
            verify(scroller.applyWheel(-120, 0))
            verify(scroller.active)
            scroller.stop()
            verify(!scroller.active)
            compare(settledSpy.count, 1, "stopping a glide settles")
            verify(scroller.applyWheel(0, -30))
            scroller.stop()
            compare(settledSpy.count, 2, "stopping a pixel stream settles")
        }

        function test_non_overflowing_view_declines_wheel() {
            verify(!shortScroller.applyWheel(-120, 0), "lets parent views scroll")
            compare(shortFlick.contentY, 0)
        }

        function test_notch_at_either_end_passes_on() {
            verify(!scroller.applyWheel(120, 0), "at the top, a notch up goes on")
            compare(flick.contentY, 0)
            flick.contentY = 1800
            verify(!scroller.applyWheel(-120, 0), "at the bottom, a notch down goes on")
            compare(flick.contentY, 1800)
            compare(movedSpy.count, 0)
            compare(settledSpy.count, 0)
            // The other way still scrolls.
            verify(scroller.applyWheel(120, 0))
            compare(scroller.targetY, 1665)
        }

        // A notch while a glide heads for the end stays here and lets the
        // glide finish smoothly, rather than snapping the view to its end.
        function test_notch_past_a_glide_end_lets_it_finish() {
            flick.contentY = 1700
            verify(scroller.applyWheel(-120, 0))
            compare(scroller.targetY, 1800, "the glide heads for the bottom")
            scroller.step(1 / 60)
            const partway = flick.contentY
            verify(partway > 1700 && partway < 1800)
            root.recording = true
            verify(scroller.applyWheel(-120, 0), "the next notch stays here")
            compare(flick.contentY, partway, "no jump to the end")
            verify(scroller.active, "the glide carries on")
            compare(settledSpy.count, 0)
            tryVerify(() => !scroller.active, 1500)
            compare(flick.contentY, 1800)
            compare(settledSpy.count, 1)
            for (let i = 1; i < root.trail.length; i++)
                verify(root.trail[i] >= root.trail[i - 1], "the glide never backs up")
            // At rest at the end, the next notch goes on.
            verify(!scroller.applyWheel(-120, 0))
        }

        // The ends are kept exactly even when they fall between pixels.
        function test_glide_reaches_an_end_between_pixels_exactly() {
            flick.contentHeight = 2000.4
            flick.contentY = 1700
            verify(scroller.applyWheel(-120, 0))
            tryVerify(() => !scroller.active, 1500)
            fuzzyCompare(flick.contentY, 1800.4, 0.0001)
        }

        function test_pixel_stream_stays_until_it_rests() {
            flick.contentY = 1790
            verify(scroller.applyWheel(0, -30))
            scroller.step(1 / 60)
            compare(flick.contentY, 1800)
            // The same stream keeps going here at the end.
            verify(scroller.applyWheel(0, -30))
            scroller.step(1 / 60)
            compare(flick.contentY, 1800)
            tryVerify(() => !scroller.active, 600, "stream rests")
            // A new stream at the end goes on; the other way still scrolls.
            verify(!scroller.applyWheel(0, -30))
            verify(scroller.applyWheel(0, 30))
            tryCompare(flick, "contentY", 1770, 500)
        }

        function test_fine_wheel_angles_move_directly() {
            verify(scroller.applyWheel(-12, 0))
            fuzzyCompare(scroller.targetY, 13.5, 0.001, "a tenth of a notch")
            scroller.step(1 / 60)
            verify(Math.abs(flick.contentY - 13.5) <= scroller.devicePixel / 2 + 0.001, "on the next frame")
            verify(scroller.active, "a fine stream is in progress")
            compare(movedSpy.count, 1)
            // A whole notch inside the stream moves directly too.
            verify(scroller.applyWheel(-120, 0))
            fuzzyCompare(scroller.targetY, 148.5, 0.001)
            scroller.step(1 / 60)
            verify(Math.abs(flick.contentY - 148.5) <= scroller.devicePixel / 2 + 0.001)
            tryVerify(() => !scroller.active, 600, "stream rests")
            compare(settledSpy.count, 1)
            // After the stream, a whole notch glides again.
            const rested = flick.contentY
            verify(scroller.applyWheel(-120, 0))
            fuzzyCompare(scroller.targetY, rested + 135, 0.001)
            verify(flick.contentY < rested + 135)
        }

        function test_fine_stream_at_end_passes_on() {
            flick.contentY = 1800
            verify(!scroller.applyWheel(-12, 0))
            compare(flick.contentY, 1800)
            verify(!scroller.active)
        }

        // The notch follows the system's "lines to scroll at a time".
        function test_notch_follows_the_system_lines() {
            compare(linesScroller.lines, Qt.styleHints.wheelScrollLines)
            compare(linesScroller.damping, 20)
            const lines = Qt.styleHints.wheelScrollLines
            const expected = lines < 0 ? linesFlick.height - linesScroller.lineHeight
                : (lines > 0 ? lines : 3) * linesScroller.lineHeight
            fuzzyCompare(linesScroller.notch, expected, 0.001)
            fuzzyCompare(linesScroller.maxAdvance, Math.max(linesScroller.notch * 2, linesFlick.height * 1.5), 0.001)
            compare(linesScroller.maxSpeed, Math.max(3000, linesFlick.height * 15))
            linesScroller.lines = 3
            fuzzyCompare(linesScroller.notch, 100, 0.001, "three lines, as a browser scrolls")
            linesScroller.lines = 6
            fuzzyCompare(linesScroller.notch, 200, 0.001)
            linesScroller.lines = -1
            fuzzyCompare(linesScroller.notch, linesFlick.height - linesScroller.lineHeight, 0.001, "a screen at a time")
            linesScroller.lines = 0
            fuzzyCompare(linesScroller.notch, 100, 0.001)
            linesScroller.lines = Qt.binding(() => Qt.styleHints.wheelScrollLines)
        }

        function test_inner_area_scrolls_first() {
            Appearance.reduceMotion = true
            mouseWheel(inner, 50, 30, 0, -120)
            compare(inner.contentY, innerScroller.notch)
            compare(outer.contentY, 0)
        }

        function test_inner_area_at_bottom_hands_page_the_wheel() {
            Appearance.reduceMotion = true
            inner.contentY = 300
            mouseWheel(inner, 50, 30, 0, -120)
            compare(inner.contentY, 300)
            compare(outer.contentY, outerScroller.notch)
        }

        function test_inner_area_at_top_hands_page_the_wheel() {
            Appearance.reduceMotion = true
            outer.contentY = 100
            mouseWheel(inner, 50, 50, 0, 120)
            compare(inner.contentY, 0)
            compare(outer.contentY, 0)
        }

        function test_inner_area_reaching_its_end_then_hands_off() {
            Appearance.reduceMotion = true
            inner.contentY = 300 - innerScroller.notch / 2
            mouseWheel(inner, 50, 30, 0, -120)
            compare(inner.contentY, 300, "the inner area reaches its end")
            compare(outer.contentY, 0)
            mouseWheel(inner, 50, 30, 0, -120)
            compare(inner.contentY, 300)
            compare(outer.contentY, outerScroller.notch, "then the page scrolls")
        }

        // The Messages conversation: rows above the content's origin still
        // take the wheel here, rather than Qt's stepped scrolling.
        function test_bottom_to_top_list_glides_with_the_wheel() {
            waitForRendering(upList, 500)
            verify(upList.contentY < 0, "the list's rows sit above its origin")
            const start = upList.contentY
            mouseWheel(upList, upList.width / 2, upList.height / 2, 0, 120)
            compare(upMovedSpy.count, 1, "the wheel came here")
            verify(upScroller.active, "and glides")
            fuzzyCompare(upScroller.targetY, start - upScroller.notch, 0.5)
            tryVerify(() => !upScroller.active, 1500)
            fuzzyCompare(upList.contentY, start - upScroller.notch, 0.5)
            // Back down to the newest, then the wheel goes on.
            mouseWheel(upList, upList.width / 2, upList.height / 2, 0, -120)
            compare(upMovedSpy.count, 2)
            tryVerify(() => !upScroller.active, 1500)
            fuzzyCompare(upList.contentY, start, 0.5)
            mouseWheel(upList, upList.width / 2, upList.height / 2, 0, -120)
            compare(upMovedSpy.count, 2, "at the newest end, a notch down goes on")
        }

        function test_bottom_to_top_list_takes_the_wheel_at_its_edges() {
            waitForRendering(upList, 500)
            mouseWheel(upList, upList.width / 2, 4, 0, 120)
            compare(upMovedSpy.count, 1, "near the top")
            upScroller.stop()
            mouseWheel(upList, upList.width / 2, upList.height - 4, 0, 120)
            compare(upMovedSpy.count, 2, "near the bottom")
        }

        // A short view held at the bottom by a top margin: the margin takes
        // the wheel too.
        function test_wheel_over_a_top_margin_scrolls() {
            waitForRendering(marginFlick, 500)
            compare(marginFlick.contentY, -marginFlick.topMargin)
            mouseWheel(marginFlick, marginFlick.width / 2, 30, 0, -120)
            compare(marginMovedSpy.count, 1, "over the margin")
            tryVerify(() => !marginScroller.active, 1500)
            fuzzyCompare(marginFlick.contentY, -marginFlick.topMargin + marginScroller.notch, 0.5)
        }
    }
}
