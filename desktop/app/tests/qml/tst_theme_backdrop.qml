// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// AMOLED stays scoped to the themes that offer it (never leaking into Fluent,
// and Hive gets its own warm blacks rather than the cool ones), Glass keeps
// translucent surfaces even when AMOLED deepens its tint, and each theme asks
// for the Windows backdrop it should have.
Item {
    id: root
    width: 200
    height: 120

    Item {
        width: 80
        height: 32
        GlassRim { id: rim }
    }

    // A rim its control hides (a text button, an unselected nav item).
    Item {
        y: 40
        width: 80
        height: 32
        GlassRim { id: hiddenRim; visible: false }
    }

    TestCase {
        name: "ThemeBackdrop"

        // The bars over the mirror and the camera are near black in every
        // theme: "on" and "recording" have to show there in light mode too.
        function luminance(color) {
            const part = (v) => v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4)
            return 0.2126 * part(color.r) + 0.7152 * part(color.g) + 0.0722 * part(color.b)
        }
        function test_colors_on_dark_bars_show_in_every_theme_data() {
            const rows = []
            for (const theme of ["bloom", "hive", "glass", "graphite", "fluent"]) {
                for (const mode of ["light", "dark"])
                    rows.push({ tag: theme + " " + mode, theme: theme, mode: mode })
            }
            return rows
        }
        function test_colors_on_dark_bars_show_in_every_theme(data) {
            Preferences.theme = data.theme
            Preferences.colorMode = data.mode
            const bar = luminance(Qt.color("#121212"))
            for (const color of [Theme.primaryOnDark, Theme.errorOnDark, Theme.overlayInk])
                verify((luminance(color) + 0.05) / (bar + 0.05) >= 4.5, data.tag + ": " + color)
        }

        function test_graphite_button_shadow() {
            Preferences.theme = "graphite"
            Preferences.colorMode = "light"
            compare(Theme.buttonShadow.toString(), "#d5cfc2")
            Preferences.colorMode = "dark"
            compare(Theme.buttonShadow.toString(), "#26272a")
        }

        function cleanup() {
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Preferences.seed = ""
            Preferences.amoled = false
            Preferences.fluentBackdrop = "mica"
            Preferences.backdrop = true
            Appearance.contrastColors = ""
        }

        // Glass is translucent by design: turning the Mica switch off (in
        // another theme, or before Glass followed it) never makes it opaque.
        function test_percent_prefix_is_not_another_argument() {
            for (const level of [1, 2])
                compare(Theme.formatArgs("%%1 · %2", [level, "1s 20d"]), "%" + level + " · 1s 20d")
            compare(Theme.formatArgs("%1 %%2 %%3", ["%2", 2, 50]), "%2 %2 %50")
            compare(Theme.formatArgs("%2 %1%", [1, "ETA"]), "ETA 1%")
            // In the language's own digits; a name or a time stays as it's written.
            const persian = Qt.locale("fa_IR")
            compare(Theme.formatArgs("%L1٪ · %2", [80, "1h 20m"], persian), "۸۰٪ · 1h 20m")
            compare(Theme.formatArgs("%L1 %L2 %L3", ["K", 5, "%L2"], persian), "K ۵ %L2")
            compare(Theme.formatArgs("%L1% · %L4", [80, 2]), "80% · %L4")
        }

        function test_glass_always_has_its_backdrop() {
            Preferences.theme = "glass"
            Preferences.backdrop = false
            verify(Theme.backdropWanted, "Glass keeps its Acrylic with the switch off")
            Preferences.colorMode = "dark"
            Preferences.seed = "black"
            Preferences.amoled = true
            verify(Theme.backdropWanted, "Glass keeps its Acrylic in AMOLED mode")
        }

        function test_mica_switch_controls_bloom_and_graphite() {
            for (const look of ["bloom", "graphite"]) {
                Preferences.theme = look
                Preferences.backdrop = true
                verify(Theme.backdropWanted, look + " shows Mica with the switch on")
                Preferences.backdrop = false
                verify(!Theme.backdropWanted, look + " is opaque with the switch off")
            }
            // Pure black covers Mica.
            Preferences.theme = "graphite"
            Preferences.backdrop = true
            Preferences.colorMode = "dark"
            Preferences.amoled = true
            verify(!Theme.backdropWanted)
        }

        function test_fluent_and_hive_ignore_the_mica_switch() {
            Preferences.theme = "fluent"
            Preferences.backdrop = false
            verify(Theme.backdropWanted, "Fluent follows its own backdrop choice")
            Preferences.fluentBackdrop = "none"
            verify(!Theme.backdropWanted)
            Preferences.theme = "hive"
            Preferences.backdrop = true
            verify(!Theme.backdropWanted, "Hive keeps its fixed colors")
        }

        // Every button and chip has a rim: the other themes build nothing for it.
        function test_glass_rim_builds_only_in_glass() {
            for (const look of ["bloom", "graphite", "fluent", "hive"]) {
                Preferences.theme = look
                verify(rim.item === null, look + " builds no rim")
            }
            Preferences.theme = "glass"
            tryVerify(() => rim.item !== null, 1000, "Glass builds its rim")
            compare(rim.item.width, 80)
            Preferences.theme = "bloom"
            tryVerify(() => rim.item === null, 1000, "and drops it on leaving Glass")
        }

        // In Glass a rim builds the first time it shows, and is kept.
        function test_a_hidden_glass_rim_builds_nothing_until_it_shows() {
            Preferences.theme = "glass"
            tryVerify(() => rim.item !== null, 1000)
            compare(hiddenRim.item, null, "a hidden rim builds no shader")
            hiddenRim.visible = true
            tryVerify(() => hiddenRim.item !== null, 1000, "built once it shows")
            hiddenRim.visible = false
            verify(hiddenRim.item !== null, "and kept while hidden again")
            Preferences.theme = "bloom"
            tryVerify(() => hiddenRim.item === null, 1000, "dropped on leaving Glass")
        }

        // The switch's label ("Mica backdrop") only shows where it's true.
        function test_mica_switch_shows_only_for_the_themes_it_controls() {
            Preferences.theme = "bloom"
            verify(Theme.micaSwitchShown)
            Preferences.theme = "graphite"
            verify(Theme.micaSwitchShown)
            Preferences.theme = "glass"
            verify(!Theme.micaSwitchShown, "Glass always has its own backdrop")
            Preferences.theme = "fluent"
            verify(!Theme.micaSwitchShown)
            Preferences.theme = "hive"
            verify(!Theme.micaSwitchShown)
        }

        function test_amoled_never_leaks_into_fluent_or_hive() {
            Preferences.colorMode = "dark"
            Preferences.seed = "black"
            Preferences.amoled = true

            Preferences.theme = "fluent"
            verify(!Theme.amoled, "Fluent must not inherit AMOLED from Black seed")
            verify(Theme.surface !== Qt.color("#000000"), "Fluent keeps its own surface")
            verify(Theme.layerFill.a < 1.0, "Fluent page layer stays translucent over the backdrop")

            Preferences.theme = "hive"
            verify(!Theme.amoled, "Hive must not take the cool AMOLED ramp")
        }

        // Hive dark with Pure black: its own warm ramp from tokens.json, quieter
        // comb, hairlines instead of glow, a deeper scrim.
        function test_hive_dark_amoled_uses_the_warm_ramp() {
            Preferences.theme = "hive"
            Preferences.colorMode = "dark"
            Preferences.amoled = true
            verify(Theme.hiveAmoled)
            verify(!Theme.amoled, "not the generic cool override")
            compare(Theme.surface, Qt.color("#000000"))
            compare(Theme.surfaceContainerLow, Qt.color("#070605"))
            compare(Theme.surfaceContainer, Qt.color("#0D0C0B"))
            compare(Theme.surfaceContainerHigh, Qt.color("#151412"))
            compare(Theme.surfaceContainerHighest, Qt.color("#1E1C19"))
            compare(Theme.outlineVariant, Qt.color("#2E2A25"))
            compare(Theme.secondaryContainer, Qt.color("#221E1A"))
            // Honey and ink stay Hive's.
            compare(Theme.primary, Qt.color("#FFB95F"))
            compare(Theme.surfaceContent, Qt.color("#EDE6DD"))

            fuzzyCompare(Theme.combLine.a, 0.16, 0.005)
            fuzzyCompare(Theme.combGlow.a, 0.45, 0.005)
            fuzzyCompare(Theme.cardBorder.a, 0.20, 0.005)
            fuzzyCompare(Theme.cardColor.a, 0.94, 0.005)
            fuzzyCompare(Theme.scrim.a, 0.72, 0.005)
            compare(Theme.glow.a, 0, "no honey halo on black")
            // The deep honey card, #261806, with a 22% honey hairline.
            fuzzyCompare(Theme.heroColor.r * 255, 0x26, 1)
            fuzzyCompare(Theme.heroColor.g * 255, 0x18, 1)
            fuzzyCompare(Theme.heroColor.b * 255, 0x06, 1)
            fuzzyCompare(Theme.heroBorder.a, 0.22, 0.005)
            // Every surface keeps a hair of warmth: red above blue.
            for (const c of [Theme.surfaceContainerLow, Theme.surfaceContainer,
                             Theme.surfaceContainerHigh, Theme.surfaceContainerHighest])
                verify(c.r > c.b, "warm, not cool: " + c)
        }

        // Pure black changes nothing for Hive light (Wax) or with the switch off.
        function test_hive_dark_and_wax_are_unchanged() {
            Preferences.theme = "hive"
            Preferences.colorMode = "dark"
            Preferences.amoled = false
            verify(!Theme.hiveAmoled)
            compare(Theme.surface, Qt.color("#121214"))
            compare(Theme.surfaceContainer, Qt.color("#1A1A1D"))
            compare(Theme.outlineVariant, Qt.color("#34312D"))
            fuzzyCompare(Theme.combLine.a, 0.27, 0.005)
            fuzzyCompare(Theme.combGlow.a, 0.70, 0.005)
            fuzzyCompare(Theme.cardBorder.a, 0.14, 0.005)
            fuzzyCompare(Theme.scrim.a, 0.5, 0.005)
            fuzzyCompare(Theme.glow.a, 0.30, 0.005)
            compare(Theme.heroBorder, Theme.outlineVariant)

            Preferences.colorMode = "light"
            Preferences.amoled = true
            verify(!Theme.hiveAmoled, "Pure black is for dark only")
            compare(Theme.surface, Qt.color("#FFF8F3"))
            fuzzyCompare(Theme.combLine.a, 0.11, 0.005)
            fuzzyCompare(Theme.glow.a, 0.22, 0.005)
        }

        // The other themes' Pure black keeps its cool ramp.
        function test_other_themes_keep_the_cool_amoled_ramp() {
            Preferences.colorMode = "dark"
            Preferences.seed = "black"
            Preferences.amoled = true
            for (const look of ["graphite", "bloom", "glass"]) {
                Preferences.theme = look
                verify(!Theme.hiveAmoled, look)
                compare(Theme.surfaceContainer, Qt.color("#0A0B0E"), look)
                compare(Theme.surfaceContainerHigh, Qt.color("#121318"), look)
                compare(Theme.outlineVariant, Qt.color("#22242C"), look)
                fuzzyCompare(Theme.scrim.a, 0.5, 0.005, look)
                compare(Theme.heroBorder, Theme.outlineVariant, look)
            }
        }

        // Bloom in light mode: the page takes the deeper tone, cards the light
        // surface, tiles the tonal color, so each stands out from the one
        // under it. The phone's card keeps its peach. Dark is as it was.
        function test_blooms_light_surfaces_step_from_page_to_card_to_tile() {
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Preferences.seed = "honey"
            verify(Theme.bloomLight)
            compare(Theme.tonedSurface.toString(), "#f7e9da")
            compare(Theme.cardColor.toString(), "#fff8f3")
            compare(Theme.tileColor.toString(), "#f3e0cb")
            compare(Theme.heroColor.toString(), "#ffe6cb")
            compare(Theme.pageFill(Theme.surfaceContainerHigh), Theme.surface)
            // Home keeps its own look: toned cards, with deeper tiles on them.
            compare(Theme.homeCardColor, Theme.tonedSurface)
            verify(Theme.homeTileColor !== Theme.homeCardColor)
            verify(Theme.homeTileColor !== Theme.tileColor)
            Preferences.colorMode = "dark"
            verify(!Theme.bloomLight)
            compare(Theme.cardColor, Theme.tonedSurface)
            compare(Theme.homeCardColor, Theme.cardColor)
            compare(Theme.homeTileColor, Theme.tileColor)
            compare(Theme.pageFill(Theme.surfaceContainerHigh), Theme.surfaceContainerHigh)
        }

        // Windows' high contrast: its colors and nothing else, in any theme.
        function test_high_contrast_takes_over_every_theme() {
            const colors = { dark: true, window: "#000000", text: "#ffffff", highlight: "#1aebff",
                             highlightText: "#000000", link: "#ffff00" }
            Appearance.contrastColors = JSON.stringify(colors)
            for (const look of ["hive", "bloom", "glass", "graphite", "fluent"]) {
                Preferences.theme = look
                compare(Theme.surface.toString(), "#000000", look)
                compare(Theme.surfaceContent.toString(), "#ffffff", look)
                compare(Theme.primary.toString(), "#1aebff", look)
                compare(Theme.cardBorder.toString(), "#ffffff", look + " outlines its cards")
                verify(Theme.dark && !Theme.backdropWanted, look)
                compare(Theme.fontDisplay, Theme.fontUi, look + " reads in plain type")
            }
            Appearance.contrastColors = ""
            Preferences.theme = "hive"
            verify(Theme.hive)
        }

        function test_amoled_applies_to_graphite_bloom_and_glass() {
            Preferences.colorMode = "dark"
            Preferences.seed = "black"
            Preferences.amoled = true

            Preferences.theme = "graphite"
            verify(Theme.amoled)
            compare(Theme.surface, Qt.color("#000000"))

            Preferences.theme = "bloom"
            verify(Theme.amoled)
            compare(Theme.surface, Qt.color("#000000"))

            Preferences.theme = "glass"
            verify(Theme.amoled)
            compare(Theme.surface, Qt.color("#000000"))
        }

        function test_glass_amoled_keeps_translucent_surfaces() {
            Preferences.colorMode = "dark"
            Preferences.theme = "glass"
            Preferences.seed = "black"
            Preferences.amoled = true

            verify(Theme.cardColor.a < 1.0, "Glass AMOLED cards stay translucent: " + Theme.cardColor.a)
            verify(Theme.heroColor.a < 1.0, "Glass AMOLED hero stays translucent: " + Theme.heroColor.a)
            verify(Theme.railColor.a < 1.0, "Glass AMOLED rail stays translucent: " + Theme.railColor.a)
            verify(Theme.tileColor.a < 1.0, "Glass AMOLED tiles stay translucent: " + Theme.tileColor.a)
        }

        function test_glass_light_keeps_luminous_translucent_surfaces() {
            Preferences.colorMode = "light"
            Preferences.theme = "glass"
            Preferences.seed = "honey"
            Preferences.amoled = false

            verify(Theme.cardColor.a < 1.0 && Theme.cardColor.a >= 0.45, "Glass light card stays luminous and translucent: " + Theme.cardColor.a)
            verify(Theme.tileColor.a < 1.0 && Theme.tileColor.a >= 0.40, "Glass light tile stays luminous and translucent: " + Theme.tileColor.a)
            verify(Theme.cardBorder.a >= 0.50, "Glass light specular hairline is crisp: " + Theme.cardBorder.a)
        }
    }
}
