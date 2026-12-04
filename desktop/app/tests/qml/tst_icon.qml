// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// Icon draws a Material Symbols glyph at a size on the ramp, filled for
// selected and "on" states; PathIcon draws the vector marks.
Item {
    id: root
    width: 200
    height: 120

    // The bundled icon font, as the app loads it (cargo xtask icons cuts it).
    FontLoader { source: Qt.resolvedUrl("../../../../assets/icons/MaterialSymbolsRounded-NL.ttf") }

    Icon { id: icon; name: Icons.home }
    Icon { id: back; x: 40; name: Icons.back }
    Item {
        x: 80
        width: 40
        height: 40
        LayoutMirroring.enabled: true
        LayoutMirroring.childrenInherit: true
        Icon { id: mirroredBack; name: Icons.back }
        Icon { id: mirroredHome; x: 20; name: Icons.home }
    }
    PathIcon { id: mark; y: 60; path: Icons.mark; largePath: Icons.markLarge }

    function glyph(item) {
        for (let i = 0; i < item.children.length; i++) {
            if (item.children[i].font !== undefined)
                return item.children[i]
        }
        return null
    }

    TestCase {
        name: "Icon"
        when: windowShown

        function cleanup() {
            icon.size = Theme.iconMd
            icon.filled = false
            icon.opticalX = 0
            icon.curveRendered = false
            Preferences.colorMode = "light"
        }

        function test_the_ramp_comes_from_the_tokens() {
            compare(Theme.iconRamp, [12, 16, 18, 20, 24, 32, 40])
        }

        function test_sizes_snap_to_the_ramp_data() {
            return [
                { tag: "below the ramp", size: 8, want: 12 },
                { tag: "on a step", size: 12, want: 12 },
                { tag: "nearer the lower step", size: 13, want: 12 },
                { tag: "halfway goes up", size: 14, want: 16 },
                { tag: "halfway between 16 and 18", size: 17, want: 18 },
                { tag: "fractional", size: 19.4, want: 20 },
                { tag: "halfway between 20 and 24", size: 22, want: 24 },
                { tag: "halfway between 24 and 32", size: 28, want: 32 },
                { tag: "nearer 32", size: 35, want: 32 },
                { tag: "above the ramp", size: 64, want: 40 }
            ]
        }

        function test_sizes_snap_to_the_ramp(data) {
            icon.size = data.size
            compare(icon.pixelSize, data.want)
            compare(icon.implicitWidth, data.want)
            compare(icon.implicitHeight, data.want)
            const text = root.glyph(icon)
            compare(text.font.pixelSize, data.want)
            compare(text.width, data.want)
        }

        function test_the_glyph_sits_on_whole_pixels_in_a_bigger_box() {
            icon.size = 18
            icon.width = 33
            icon.height = 33
            const text = root.glyph(icon)
            compare(text.x, Math.round((33 - 18) / 2))
            compare(text.x % 1, 0)
            icon.width = Qt.binding(() => icon.implicitWidth)
            icon.height = Qt.binding(() => icon.implicitHeight)
        }

        function test_filled_sets_the_fill_axis() {
            const text = root.glyph(icon)
            compare(text.font.variableAxes["FILL"], 0)
            icon.filled = true
            compare(text.font.variableAxes["FILL"], 1)
            // The same size: state is never shown by growing.
            compare(icon.pixelSize, Theme.iconMd)
        }

        function test_optical_size_follows_the_size_within_the_fonts_range() {
            const text = root.glyph(icon)
            icon.size = 16
            compare(text.font.variableAxes["opsz"], 20)
            icon.size = 24
            compare(text.font.variableAxes["opsz"], 24)
            icon.size = 40
            compare(text.font.variableAxes["opsz"], 40)
        }

        function test_a_surface_can_pick_its_own_optical_size() {
            const text = root.glyph(icon)
            icon.size = 20
            icon.opticalSize = 24
            compare(text.font.variableAxes["opsz"], 24)
            compare(icon.pixelSize, 20)
            icon.opticalSize = Qt.binding(() => Theme.iconOpticalSize(icon.pixelSize))
            compare(text.font.variableAxes["opsz"], 20)
        }

        function test_weight_and_grade_come_from_the_tokens() {
            const text = root.glyph(icon)
            compare(text.font.variableAxes["wght"], Theme.iconWeight)
            compare(text.font.variableAxes["GRAD"], 0)
            Preferences.colorMode = "dark"
            compare(text.font.variableAxes["GRAD"], -25)
        }

        function test_a_surface_can_pick_its_own_weight() {
            const text = root.glyph(icon)
            icon.weight = 300
            compare(text.font.variableAxes["wght"], 300)
            icon.weight = Qt.binding(() => Theme.iconWeight)
        }

        function test_drawn_natively_unless_it_moves() {
            const text = root.glyph(icon)
            compare(text.renderType, Text.NativeRendering)
            icon.curveRendered = true
            compare(text.renderType, Text.CurveRendering)
        }

        function test_play_takes_an_optical_nudge() {
            const text = root.glyph(icon)
            const centred = text.x
            icon.opticalX = 1
            compare(text.x, centred + 1)
        }

        function test_one_way_glyphs_flip_in_right_to_left_layouts() {
            const scaleOf = item => root.glyph(item).transform[0].xScale
            verify(back.mirrorRtl && !icon.mirrorRtl)
            compare(scaleOf(back), 1, "left to right")
            compare(scaleOf(mirroredBack), -1, "a pointing glyph, right to left")
            compare(scaleOf(mirroredHome), 1, "a symmetric glyph, right to left")
        }

        function test_the_glyph_is_silent_to_screen_readers() {
            verify(root.glyph(icon).Accessible.ignored)
        }

        function test_the_mark_switches_to_its_large_form_from_32_device_pixels() {
            const shapePath = mark.children[0].data[0]
            const dpr = mark.Screen.devicePixelRatio
            mark.size = Math.floor(31 / dpr)
            verify(!mark.large)
            compare(shapePath.pathElements[0].path, Icons.mark)
            mark.size = Math.ceil(32 / dpr)
            verify(mark.large)
            compare(shapePath.pathElements[0].path, Icons.markLarge)
            compare(mark.implicitWidth, Math.ceil(32 / dpr))
        }
    }
}
