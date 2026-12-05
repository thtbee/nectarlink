// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// AMOLED stays scoped to the themes that offer it (never leaking into Fluent or
// Hive), and Glass keeps translucent surfaces even when AMOLED deepens its tint.
Item {
    id: root
    width: 200
    height: 120

    TestCase {
        name: "ThemeBackdrop"

        function cleanup() {
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Preferences.seed = ""
            Preferences.amoled = false
            Preferences.fluentBackdrop = "mica"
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
