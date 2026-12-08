// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// AMOLED stays scoped to the themes that offer it (never leaking into Fluent or
// Hive), Glass keeps translucent surfaces even when AMOLED deepens its tint,
// and each theme asks for the Windows backdrop it should have.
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

        function cleanup() {
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Preferences.seed = ""
            Preferences.amoled = false
            Preferences.fluentBackdrop = "mica"
            Preferences.backdrop = true
        }

        // Glass is translucent by design: turning the Mica switch off (in
        // another theme, or before Glass followed it) never makes it opaque.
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
            verify(!Theme.amoled, "Hive must not inherit AMOLED from Black seed")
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
