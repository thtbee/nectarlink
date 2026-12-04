// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// Settings draws either its stroke icons or, for the icons it shares with
// the rest of the app and for Appearance, Material glyphs; a ListRow and a
// FoldHeader take either one.
Item {
    id: root
    width: 640
    height: 460

    FontLoader { source: Qt.resolvedUrl("../../../../assets/icons/MaterialSymbolsRounded-NL.ttf") }

    SettingsIcon { id: stroke; source: StrokeIcons.settingsCall }
    SettingsIcon { id: glyph; x: 40; source: Icons.photo }
    SettingsIcon { id: empty; x: 80 }
    SettingsIcon {
        id: light
        x: 120
        width: 24; height: 24
        source: Icons.palette
        weight: 300
        opticalSize: 24
    }
    ListRow {
        id: row
        y: 60
        width: 600
        iconPath: Icons.refresh
        title: "Check for updates"
    }
    ListRow {
        id: strokeRow
        y: 140
        width: 600
        iconPath: StrokeIcons.lock
        title: "Type latest code"
    }
    FoldHeader {
        id: header
        y: 220
        width: 600
        iconPath: Icons.photo
        title: "Photos"
    }
    ListRow {
        id: lightRow
        y: 300
        width: 600
        iconPath: Icons.colorDrop
        lightIcon: true
        title: "Color"
    }
    FoldHeader {
        id: lightHeader
        y: 370
        width: 600
        iconPath: Icons.palette
        lightIcon: true
        title: "Appearance"
    }

    // The item a SettingsIcon's Loader made.
    function drawn(icon) {
        for (let i = 0; i < icon.children.length; i++) {
            if (icon.children[i].item !== undefined)
                return icon.children[i].item
        }
        return null
    }
    function textOf(item) {
        for (let i = 0; i < item.children.length; i++) {
            if (item.children[i].font !== undefined)
                return item.children[i]
        }
        return null
    }
    function findIcon(item) {
        for (let i = 0; i < item.children.length; i++) {
            const c = item.children[i]
            if (c.isGlyph !== undefined)
                return c
            const deeper = findIcon(c)
            if (deeper)
                return deeper
        }
        return null
    }

    TestCase {
        name: "SettingsIcon"
        when: windowShown

        function test_a_path_draws_a_stroke_icon() {
            verify(!stroke.isGlyph)
            const item = root.drawn(stroke)
            verify(item !== null)
            compare(item.path, StrokeIcons.settingsCall)
        }

        function test_a_glyph_draws_a_material_icon() {
            verify(glyph.isGlyph)
            const item = root.drawn(glyph)
            verify(item !== null)
            compare(item.name, Icons.photo)
            compare(root.textOf(item).font.family, Icons.fontFamily)
        }

        function test_nothing_is_drawn_without_a_source() {
            compare(root.drawn(empty), null)
        }

        function test_a_glyph_takes_its_weight_and_optical_size() {
            const axes = root.textOf(root.drawn(light)).font.variableAxes
            compare(axes["wght"], 300)
            compare(axes["opsz"], 24)
            compare(axes["FILL"], 0)
            compare(root.drawn(light).pixelSize, 24)
            // Without its own optical size, a glyph follows the ramp rule.
            compare(root.textOf(root.drawn(glyph)).font.variableAxes["opsz"], Theme.iconOpticalSize(20))
        }

        function test_rows_and_headers_take_either() {
            const rowIcon = root.findIcon(row)
            verify(rowIcon.isGlyph)
            compare(root.drawn(rowIcon).name, Icons.refresh)
            const strokeIcon = root.findIcon(strokeRow)
            verify(!strokeIcon.isGlyph)
            compare(root.drawn(strokeIcon).path, StrokeIcons.lock)
            const headerIcon = root.findIcon(header)
            verify(headerIcon.isGlyph)
            compare(root.drawn(headerIcon).name, Icons.photo)
        }

        function test_the_light_set_comes_from_the_tokens() {
            compare(Theme.iconLightWeight, 300)
            compare(Theme.iconLightOpticalSize, 24)
        }

        // Settings › Appearance: 24 px glyphs in a 24 px slot, 16 px gap,
        // wght 300 at opsz 24, outlined.
        function test_appearance_rows_draw_the_light_set() {
            const icon = root.findIcon(lightRow)
            compare(icon.width, 24)
            const glyph = root.drawn(icon)
            compare(glyph.pixelSize, 24)
            const axes = root.textOf(glyph).font.variableAxes
            compare(axes["wght"], 300)
            compare(axes["opsz"], 24)
            compare(axes["FILL"], 0)
            compare(lightRow.iconGap, 16)
            // Every other row keeps today's 20 px slot and 14 px gap.
            compare(row.iconSize, 20)
            compare(row.iconGap, 14)
            compare(root.textOf(root.drawn(root.findIcon(row))).font.variableAxes["wght"], Theme.iconWeight)
        }

        // Its header glyph stays 20 px, drawn at opsz 24 and wght 300.
        function test_the_appearance_header_draws_the_light_set() {
            const glyph = root.drawn(root.findIcon(lightHeader))
            compare(glyph.pixelSize, 20)
            const axes = root.textOf(glyph).font.variableAxes
            compare(axes["wght"], 300)
            compare(axes["opsz"], 24)
        }
    }
}
