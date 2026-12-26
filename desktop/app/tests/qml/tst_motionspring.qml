// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The motion system's spring: the same curve at 60 and 144 Hz, the overshoot
// its damping asks for (none when critically damped), a gesture's speed
// carried on, a long stall that doesn't throw it, and a stop exactly on the
// target. Stepped by hand here, frame by frame.
Item {
    id: root

    MotionSpring {
        id: spring
        stiffness: 620
        damping: 38
    }

    TestCase {
        name: "MotionSpring"

        function init() {
            spring.enabled = true
            spring.stiffness = 620
            spring.damping = 38
            spring.jump(0)
            spring.target = 0
        }

        // Aims at `to`, then steps it at `hz` for `seconds`; returns the
        // value at each frame.
        function run(to, hz, seconds) {
            spring.target = to
            spring.stop()
            spring._fresh = false
            const out = []
            const frames = Math.round(seconds * hz)
            for (let i = 0; i < frames; i++) {
                spring.advance(1 / hz)
                out.push(spring.value)
            }
            return out
        }

        function test_a_new_target_starts_it_running() {
            spring.target = 1
            verify(spring.running)
            spring.jump(1)
            verify(!spring.running)
            compare(spring.value, 1)
        }

        function test_the_same_curve_at_60_and_144_hz() {
            // 1/12 s is a whole number of frames at both rates.
            const at60 = run(1, 60, 1 / 12)
            const slow = at60[at60.length - 1]
            spring.jump(0)
            spring.target = 0
            const at144 = run(1, 144, 1 / 12)
            const fast = at144[at144.length - 1]
            verify(Math.abs(slow - fast) < 1e-6, "60 Hz " + slow + ", 144 Hz " + fast)
            verify(slow > 0.7, "most of the way in 83 ms: " + slow)
        }

        function test_it_moves_on_every_frame_at_144_hz() {
            const frames = run(1, 144, 0.1)
            for (let i = 1; i < frames.length; i++)
                verify(frames[i] > frames[i - 1], "frame " + i + " moved")
        }

        function test_a_hair_of_overshoot_then_exactly_on_target() {
            let settled = 0
            const count = () => settled++
            spring.settled.connect(count)
            const frames = run(1, 144, 1)
            spring.settled.disconnect(count)
            const peak = Math.max(...frames)
            verify(peak > 1.02 && peak < 1.03, "about 2.5% over: " + peak)
            compare(spring.value, 1)
            compare(spring.velocity, 0)
            compare(settled, 1)
        }

        function test_critically_damped_never_passes_the_target() {
            spring.stiffness = 900
            spring.damping = 60
            const frames = run(1, 144, 1)
            verify(Math.max(...frames) <= 1)
            compare(spring.value, 1)
        }

        function test_a_gestures_speed_carries_on() {
            spring.jump(0.6)
            spring.velocity = 6
            const frames = run(1, 144, 0.05)
            verify(frames[0] > 0.6 + 6 / 144 * 0.5, "it keeps going at the speed it was let go: " + frames[0])
        }

        function test_a_long_stall_does_not_throw_it() {
            spring.target = 1
            spring.stop()
            spring._fresh = false
            spring.advance(2)
            verify(spring.value < 1.05, "a 2 s stall counts as one short frame: " + spring.value)
        }

        function test_the_first_frame_after_a_change_moves() {
            spring.target = 1
            spring.stop()
            verify(spring._fresh)
            spring.advance(0)
            verify(spring.value > 0.03, "moves on the first frame: " + spring.value)
        }

        function test_off_it_follows_at_once() {
            spring.enabled = false
            spring.target = 1
            compare(spring.value, 1)
            verify(!spring.running)
        }
    }
}
