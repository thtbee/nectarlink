// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// A Glass switch that's off stays readable on a light card: its track stands
// out from the card, and the thumb from the track, by at least 3:1.
Item {
    id: root
    width: 200
    height: 120

    Toggle {
        id: toggle
        label: "Switch"
        checked: false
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

        function cleanup() {
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Preferences.seed = ""
            toggle.checked = false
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
