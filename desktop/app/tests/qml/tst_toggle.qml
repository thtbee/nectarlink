// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The switch: it moves on the click, before `checked` follows, holds that
// through an older value arriving, eases back with a reason when the change
// doesn't come, and works from the keyboard, a screen reader and a drag.
// It springs (a hair over in Bloom, none in Fluent), and with reduced
// motion it jumps and fades its colors. A Glass switch that's off stays
// readable on a light card.
Item {
    id: root
    width: 240
    height: 160

    // Whether the source changes inside `toggled`, as a setting does.
    property bool syncSource: false
    property var reported: []
    property real maxPos: 0
    property real minPos: 1

    Toggle {
        id: toggle
        x: 100
        y: 60
        label: "Switch"
        checked: false
        onToggled: (on) => {
            root.reported = root.reported.concat([on])
            if (root.syncSource)
                toggle.checked = on
        }
    }

    Connections {
        target: toggle
        function onPosChanged() {
            root.maxPos = Math.max(root.maxPos, toggle.pos)
            root.minPos = Math.min(root.minPos, toggle.pos)
        }
    }

    // A switch in a chip: it only shows; the chip flips it.
    Rectangle {
        id: chip
        x: 10
        y: 110
        width: 120
        height: 30
        property int taps: 0
        Toggle {
            id: shown
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            compact: true
            interactive: false
            label: "Shown"
            onToggled: (on) => shown.checked = on
        }
        TapHandler {
            onTapped: {
                chip.taps++
                shown.flip()
            }
        }
    }

    // WCAG relative luminance of an opaque color.
    function luminance(c) {
        const channel = (v) => v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4)
        return 0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b)
    }

    // `top` drawn over the opaque `bottom`.
    function over(top, bottom) {
        const a = top.a
        return Qt.rgba(top.r * a + bottom.r * (1 - a), top.g * a + bottom.g * (1 - a),
                       top.b * a + bottom.b * (1 - a), 1)
    }

    function contrast(a, b) {
        const la = luminance(a)
        const lb = luminance(b)
        return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05)
    }

    TestCase {
        name: "Toggle"
        when: windowShown

        function init() {
            root.syncSource = false
            root.reported = []
            toggle.enabled = true
            toggle.confirmTimeout = 4000
            toggle.checked = false
            toggle.reject("")
            toggle.failure = ""
            tryCompare(toggle, "pos", 0)
            root.maxPos = 0
            root.minPos = 1
        }

        function cleanup() {
            Appearance.reduceMotion = true
            toggle.motion = "spring"
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Preferences.seed = ""
            toggle.checked = false
            toggle.reject("")
            toggle.failure = ""
        }

        function test_a_click_moves_it_before_checked_changes() {
            Appearance.reduceMotion = false
            mouseClick(toggle)
            compare(root.reported, [true])
            verify(toggle.shownOn, "shows the new state at once")
            verify(!toggle.checked, "the owner decides")
            verify(toggle.pending)
            compare(toggle.Accessible.checked, true, "screen readers hear what was chosen")
            tryVerify(() => toggle.pos > 0.05, 500, "the knob is on its way")
            verify(!toggle.checked)
            // The change arrives: nothing jumps, nothing waits.
            toggle.checked = true
            verify(!toggle.pending)
            verify(toggle.shownOn)
            tryVerify(() => Math.abs(toggle.pos - 1) < 0.002, 2000)
        }

        function test_a_setting_that_changes_at_once_is_confirmed_at_once() {
            root.syncSource = true
            mouseClick(toggle)
            verify(toggle.checked)
            verify(toggle.shownOn)
            verify(!toggle.pending)
        }

        function test_an_older_value_on_the_way_doesnt_flicker() {
            let shownChanges = 0
            const count = () => shownChanges++
            toggle.shownOnChanged.connect(count)
            mouseClick(toggle)
            mouseClick(toggle)
            compare(root.reported, [true, false])
            compare(shownChanges, 2)
            verify(!toggle.shownOn)
            // The first click's answer arrives after the second click.
            toggle.checked = true
            verify(!toggle.shownOn, "the older answer is ignored")
            toggle.checked = false
            verify(!toggle.shownOn)
            verify(!toggle.pending)
            toggle.shownOnChanged.disconnect(count)
            compare(shownChanges, 2, "it never went back to on")
        }

        function test_no_answer_eases_it_back_and_says_why() {
            Appearance.reduceMotion = false
            toggle.confirmTimeout = 150
            mouseClick(toggle)
            verify(toggle.shownOn)
            tryCompare(toggle, "shownOn", false, 2000)
            compare(toggle.failure, "Couldn't change this. Try again.")
            compare(toggle.Accessible.description, toggle.failure)
            const tip = findChild(toggle, "toggleFailureTip")
            verify(tip.visible, "the reason shows without hovering")
            tryVerify(() => toggle.pos < 0.002, 2000, "it eases back")
            verify(root.maxPos > 0, "it had moved")
        }

        function test_a_rejected_change_goes_back_with_its_reason() {
            mouseClick(toggle)
            verify(toggle.pending)
            toggle.reject("Pixel 9 said no")
            verify(!toggle.shownOn)
            verify(!toggle.pending)
            compare(toggle.failure, "Pixel 9 said no")
            verify(findChild(toggle, "toggleFailureTip").visible)
            // The next click clears it.
            mouseClick(toggle)
            compare(toggle.failure, "")
            tryVerify(() => findChild(toggle, "toggleFailureTip") === null, 1000, "the tip is gone")
        }

        function test_an_answer_that_matches_by_the_deadline_is_kept() {
            toggle.confirmTimeout = 150
            mouseClick(toggle)
            mouseClick(toggle)
            // Back where it started: nothing to wait for, and no complaint.
            wait(300)
            verify(!toggle.shownOn)
            compare(toggle.failure, "")
        }

        function test_space_and_enter_flip_it_once_each() {
            root.syncSource = true
            toggle.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Space)
            compare(root.reported, [true])
            keyClick(Qt.Key_Return)
            compare(root.reported, [true, false])
            keyClick(Qt.Key_Enter)
            compare(root.reported, [true, false, true])
            verify(toggle.checked)
        }

        function test_a_screen_reader_toggles_it_unless_greyed_out() {
            root.syncSource = true
            toggle.Accessible.toggleAction()
            compare(root.reported, [true])
            toggle.enabled = false
            toggle.Accessible.toggleAction()
            toggle.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Space)
            mouseClick(toggle)
            compare(root.reported, [true], "greyed out, nothing flips it")
        }

        // UI Automation's Invoke. Qt set `checked` itself when nothing took the press.
        function test_a_screen_readers_press_flips_and_reports_it() {
            root.syncSource = true
            toggle.Accessible.pressAction()
            compare(root.reported, [true])
            verify(toggle.checked)
            toggle.Accessible.pressAction()
            compare(root.reported, [true, false])
            toggle.enabled = false
            toggle.Accessible.pressAction()
            compare(root.reported, [true, false], "greyed out, nothing flips it")
        }

        function test_a_drag_past_the_middle_turns_it_on() {
            root.syncSource = true
            const y = toggle.height / 2
            mousePress(toggle, 6, y)
            mouseMove(toggle, 16, y, -1, Qt.LeftButton)
            mouseMove(toggle, 30, y, -1, Qt.LeftButton)
            mouseMove(toggle, 40, y, -1, Qt.LeftButton)
            verify(toggle.pos > 0.5, "the knob follows the pointer")
            compare(root.reported, [], "nothing changes before letting go")
            mouseRelease(toggle, 40, y)
            compare(root.reported, [true], "once, not again as a click")
            verify(toggle.checked)
        }

        function test_a_drag_back_before_letting_go_changes_nothing() {
            root.syncSource = true
            const y = toggle.height / 2
            mousePress(toggle, 6, y)
            mouseMove(toggle, 18, y, -1, Qt.LeftButton)
            mouseMove(toggle, 10, y, -1, Qt.LeftButton)
            mouseRelease(toggle, 10, y)
            compare(root.reported, [])
            verify(!toggle.checked)
            tryVerify(() => toggle.pos < 0.002, 2000, "the knob goes back")
        }

        function test_reduced_motion_jumps_and_fades_the_colors() {
            Appearance.reduceMotion = true
            root.syncSource = true
            mouseClick(toggle)
            compare(toggle.pos, 1, "the knob jumps")
            verify(toggle.tone < 1, "the colors fade in")
            tryCompare(toggle, "tone", 1, Theme.fadeFast + 500)
        }

        function test_it_springs_a_hair_over_in_bloom() {
            Appearance.reduceMotion = false
            Preferences.theme = "bloom"
            root.syncSource = true
            mouseClick(toggle)
            tryVerify(() => !toggle.pending && Math.abs(toggle.pos - 1) < 0.002 && root.maxPos > 1, 2000)
            verify(root.maxPos < 1.06, "about 5% over, half a pixel, not a bounce: " + root.maxPos)
        }

        function test_it_settles_without_overshoot_in_fluent() {
            Appearance.reduceMotion = false
            Preferences.theme = "fluent"
            root.syncSource = true
            mouseClick(toggle)
            tryVerify(() => Math.abs(toggle.pos - 1) < 0.002, 2000)
            wait(100)
            verify(root.maxPos <= 1, "critically damped: " + root.maxPos)
        }

        function test_bezier_moves_flat_with_no_overshoot() {
            Appearance.reduceMotion = false
            toggle.motion = "bezier"
            root.syncSource = true
            mouseClick(toggle)
            tryVerify(() => toggle.pos > 0 && toggle.pos < 1, 500, "it moves, not jumps")
            tryCompare(toggle, "pos", 1, 1000)
            verify(root.maxPos <= 1)
        }

        function test_hover_and_press_are_transforms_not_size() {
            Appearance.reduceMotion = true
            const thumb = findChild(toggle, "toggleThumb")
            const width = thumb.width
            const x = thumb.x
            mouseMove(toggle, toggle.width / 2, toggle.height / 2)
            tryVerify(() => Math.abs(toggle.thumbScale - 1) < 1e-6, 1000, "hovered, it's at full size")
            mousePress(toggle, toggle.width / 2, toggle.height / 2)
            verify(toggle.thumbStretch > toggle.thumbScale, "pressed, it stretches")
            compare(thumb.width, width, "its size never changes")
            compare(thumb.x, x, "nor does its place")
            mouseRelease(toggle, toggle.width / 2, toggle.height / 2)
            mouseMove(root, 5, 5)
        }

        function test_the_knob_rests_centered_in_each_end_data() {
            return [{ tag: "bloom", theme: "bloom" }, { tag: "fluent", theme: "fluent" }]
        }

        function test_the_knob_rests_centered_in_each_end(data) {
            Preferences.theme = data.theme
            root.syncSource = true
            const thumb = findChild(toggle, data.theme === "fluent" ? "toggleFluentKnob" : "toggleThumb")
            const center = () => thumb.x + thumb.width / 2
            compare(center(), toggle.height / 2)
            mouseClick(toggle)
            tryCompare(toggle, "pos", 1)
            compare(center(), toggle.width - toggle.height / 2)
        }

        function test_a_switch_in_a_chip_flips_once_from_a_click_on_it() {
            const before = shown.checked
            mouseClick(shown)
            compare(chip.taps, 1)
            compare(shown.checked, !before, "exactly one flip")
            verify(!shown.activeFocusOnTab, "the chip is the one target")
            compare(shown.height, Math.round(28 * 0.72), "drawn small, not scaled")
            compare(shown.scale, 1)
        }

        function test_light_glass_off_state_has_contrast() {
            Preferences.theme = "glass"
            Preferences.colorMode = "light"
            toggle.checked = false
            const track = findChild(toggle, "toggleTrack")
            const thumb = findChild(toggle, "toggleThumb")
            verify(track !== null && thumb !== null)
            // The colors fade into the new theme.
            wait(Theme.fadeFast + 200)
            // A white and a light grey wallpaper behind the glass card.
            for (const behind of [Qt.rgba(1, 1, 1, 1), Qt.rgba(0.78, 0.78, 0.78, 1)]) {
                for (const seed of ["", "honey", "black"]) {
                    Preferences.seed = seed
                    const card = root.over(Theme.cardColor, behind)
                    const well = root.over(track.color, card)
                    const knob = root.over(thumb.color, well)
                    const trackRatio = root.contrast(well, card)
                    const thumbRatio = root.contrast(knob, well)
                    verify(trackRatio >= 3, "track on the card is " + trackRatio.toFixed(2) + ":1 (seed '" + seed + "')")
                    verify(thumbRatio >= 3, "thumb on the track is " + thumbRatio.toFixed(2) + ":1 (seed '" + seed + "')")
                }
            }
        }
    }
}
