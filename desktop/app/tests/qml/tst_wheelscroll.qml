// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// WheelScroll smooths mouse-wheel notches and passes pixel-delta trackpad
// motion through verbatim, while leaving non-overflowing views untouched.
Item {
    id: root
    width: 320
    height: 240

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
            flick.contentY = 0
            shortFlick.contentY = 0
            scroller.notch = 135
            scroller.maxAdvance = Infinity
            scroller.enabled = true
            AppController.reduceMotion = false
            movedSpy.clear()
            settledSpy.clear()
        }

        function cleanup() {
            scroller.stop()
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

        function test_external_jump_cancels_glide() {
            verify(scroller.applyWheel(-120, 0))
            verify(scroller.active)
            // Simulate dragging ScrollRail or jumping via search.
            flick.contentY = 600
            tryVerify(() => !scroller.active, 600, "external jump stops glide")
            compare(flick.contentY, 600, "glide does not pull back from external jump")
        }

        function test_non_overflowing_view_declines_wheel() {
            verify(!shortScroller.applyWheel(-120, 0), "lets parent views scroll")
            compare(shortFlick.contentY, 0)
        }
    }
}
