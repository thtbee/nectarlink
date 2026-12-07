// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// WheelScroll smooths mouse-wheel notches, moves pixel and fine-grained wheel
// motion directly, leaves non-overflowing views untouched, and hands the wheel
// on to the view behind once its own view is at the end it's moving toward.
Item {
    id: root
    width: 320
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

    SignalSpy { id: movedSpy; target: scroller; signalName: "moved" }
    SignalSpy { id: settledSpy; target: scroller; signalName: "settled" }

    TestCase {
        name: "WheelScroll"
        when: windowShown

        property bool savedReduceMotion: false

        function initTestCase() {
            savedReduceMotion = AppController.reduceMotion
        }

        function init() {
            scroller.stop()
            shortScroller.stop()
            innerScroller.stop()
            outerScroller.stop()
            flick.contentY = 0
            shortFlick.contentY = 0
            outer.contentY = 0
            inner.contentY = 0
            scroller.notch = 135
            scroller.maxAdvance = Infinity
            scroller.enabled = true
            AppController.reduceMotion = false
            movedSpy.clear()
            settledSpy.clear()
        }

        function cleanup() {
            scroller.stop()
            innerScroller.stop()
            outerScroller.stop()
            AppController.reduceMotion = savedReduceMotion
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
            fuzzyCompare(flick.contentY, 270, 0.5)
            compare(settledSpy.count, 1)
        }

        function test_reduce_motion_jumps_without_glide() {
            AppController.reduceMotion = true
            verify(scroller.applyWheel(-120, 0))
            verify(!scroller.active, "no animation when reduceMotion is on")
            compare(flick.contentY, 135)
            compare(movedSpy.count, 1)
            compare(settledSpy.count, 1)
        }

        function test_pixel_delta_moves_verbatim() {
            verify(scroller.applyWheel(0, -48))
            compare(flick.contentY, 48)
            verify(scroller.active)
            tryVerify(() => !scroller.active, 600, "rest timer settles pixel stream")
            compare(settledSpy.count, 1)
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

        function test_notch_past_a_glide_end_passes_on() {
            flick.contentY = 1700
            verify(scroller.applyWheel(-120, 0))
            compare(scroller.targetY, 1800, "the glide heads for the bottom")
            verify(scroller.active)
            verify(!scroller.applyWheel(-120, 0), "the next notch goes on")
            compare(flick.contentY, 1800, "the view finishes at its end")
            verify(!scroller.active)
            compare(settledSpy.count, 1)
        }

        function test_pixel_stream_stays_until_it_rests() {
            flick.contentY = 1790
            verify(scroller.applyWheel(0, -30))
            compare(flick.contentY, 1800)
            // The same stream keeps going here at the end.
            verify(scroller.applyWheel(0, -30))
            compare(flick.contentY, 1800)
            tryVerify(() => !scroller.active, 600, "stream rests")
            // A new stream at the end goes on; the other way still scrolls.
            verify(!scroller.applyWheel(0, -30))
            verify(scroller.applyWheel(0, 30))
            compare(flick.contentY, 1770)
        }

        function test_fine_wheel_angles_move_directly() {
            verify(scroller.applyWheel(-12, 0))
            fuzzyCompare(flick.contentY, 13.5, 0.001, "a tenth of a notch, at once")
            verify(scroller.active, "a fine stream is in progress")
            compare(movedSpy.count, 1)
            // A whole notch inside the stream moves directly too.
            verify(scroller.applyWheel(-120, 0))
            fuzzyCompare(flick.contentY, 148.5, 0.001)
            tryVerify(() => !scroller.active, 600, "stream rests")
            compare(settledSpy.count, 1)
            // After the stream, a whole notch glides again.
            verify(scroller.applyWheel(-120, 0))
            fuzzyCompare(scroller.targetY, 283.5, 0.001)
            verify(flick.contentY < 283.5)
        }

        function test_fine_stream_at_end_passes_on() {
            flick.contentY = 1800
            verify(!scroller.applyWheel(-12, 0))
            compare(flick.contentY, 1800)
            verify(!scroller.active)
        }

        function test_inner_area_scrolls_first() {
            AppController.reduceMotion = true
            mouseWheel(inner, 50, 30, 0, -120)
            compare(inner.contentY, 135)
            compare(outer.contentY, 0)
        }

        function test_inner_area_at_bottom_hands_page_the_wheel() {
            AppController.reduceMotion = true
            inner.contentY = 300
            mouseWheel(inner, 50, 30, 0, -120)
            compare(inner.contentY, 300)
            compare(outer.contentY, 135)
        }

        function test_inner_area_at_top_hands_page_the_wheel() {
            AppController.reduceMotion = true
            outer.contentY = 100
            mouseWheel(inner, 50, 50, 0, 120)
            compare(inner.contentY, 0)
            compare(outer.contentY, 0)
        }

        function test_inner_area_reaching_its_end_then_hands_off() {
            AppController.reduceMotion = true
            inner.contentY = 200
            mouseWheel(inner, 50, 30, 0, -120)
            compare(inner.contentY, 300, "the inner area reaches its end")
            compare(outer.contentY, 0)
            mouseWheel(inner, 50, 30, 0, -120)
            compare(inner.contentY, 300)
            compare(outer.contentY, 135, "then the page scrolls")
        }
    }
}
