// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// Sidebar rail destinations keep horizontal side padding inside the rail and
// keep their label clear of the window edges (#912).
Item {
    id: root
    width: Theme.railWidth
    height: 120

    NavItem {
        id: nav
        anchors.horizontalCenter: parent.horizontalCenter
        iconPath: Icons.bell
        text: "Notifications"
    }
    NavItem {
        id: glyphNav
        y: 60
        anchors.horizontalCenter: parent.horizontalCenter
        iconPath: Icons.gamepad
        text: "Games"
    }

    function find(item, name) {
        if (!item) return null
        if (item.objectName === name) return item
        const kids = item.children || []
        for (let i = 0; i < kids.length; i++) {
            const hit = find(kids[i], name)
            if (hit) return hit
        }
        return null
    }

    TestCase {
        name: "NavItem"
        when: windowShown

        function cleanup() {
            mouseMove(root, root.width - 1, root.height - 1)
            nav.selected = false
            nav.compact = false
            nav.badge = 0
            glyphNav.selected = false
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
        }

        function test_rail_item_has_horizontal_padding_inside_rail() {
            verify(Theme.railWidth >= 92, "rail wide enough for side padding")
            const sideGap = (Theme.railWidth - nav.implicitWidth) / 2
            verify(sideGap >= 6, "at least 6 px side margin inside rail")

            const label = root.find(nav, "navLabel")
            verify(label !== null)
            verify(label.width <= nav.implicitWidth - 8, "label keeps 4 px inner margin each side")
            verify(label.width >= 76, "label keeps room for Notifications")
        }

        // A stroke icon shows selection as the rail always did: the pill,
        // the indicator colour and a touch bigger (1.05, 1.02 on hover).
        function test_a_selected_stroke_grows_a_touch() {
            const icon = root.find(nav, "navIcon")
            verify(icon !== null)
            verify(icon.stroked, "bell has its stroke drawing")
            nav.selected = false
            const settlesAt = want => tryVerify(() => Math.abs(icon.scale - want) < 1e-6, 2000,
                                                "scale " + want + ", got " + icon.scale)
            mouseMove(root, root.width - 1, root.height - 1)
            settlesAt(1)
            compare(icon.pixelSize, Theme.iconLg)
            nav.selected = true
            settlesAt(1.05)
            tryVerify(() => Qt.colorEqual(icon.color, Theme.indicatorContent), 2000, "the indicator's ink")
            compare(icon.pixelSize, Theme.iconLg, "the size stays on the ramp")
            nav.selected = false
            mouseMove(nav, nav.width / 2, 10)
            settlesAt(1.02)
            mouseMove(root, root.width - 1, root.height - 1)
            settlesAt(1)
        }

        // A glyph (an icon added since) fills instead and never grows, so
        // it's never resampled.
        function test_a_selected_glyph_fills_without_scaling() {
            const icon = root.find(glyphNav, "navIcon")
            verify(!icon.stroked)
            glyphNav.selected = false
            compare(icon.filled, false)
            compare(icon.scale, 1)
            glyphNav.selected = true
            compare(icon.filled, true)
            compare(icon.scale, 1)
            mouseMove(glyphNav, glyphNav.width / 2, 10)
            compare(icon.scale, 1)
            glyphNav.selected = false
        }

        function test_compact_mode_tightens_item_for_short_windows() {
            const prevTheme = Preferences.theme
            try {
                Preferences.theme = "hive"
                nav.compact = false
                compare(nav.implicitHeight, 54)
                nav.compact = true
                compare(nav.implicitHeight, 48)
                const label = root.find(nav, "navLabel")
                verify(label !== null)
                verify(label.y + label.height <= nav.implicitHeight)

                Preferences.theme = "fluent"
                nav.compact = false
                compare(nav.implicitHeight, 52)
                nav.compact = true
                compare(nav.implicitHeight, 46)
                verify(label.y + label.height <= nav.implicitHeight)
            } finally {
                nav.compact = false
                Preferences.theme = prevTheme
            }
        }

        function test_fluent_keeps_full_rail_icon_size() {
            const icon = root.find(nav, "navIcon")
            const label = root.find(nav, "navLabel")
            verify(icon !== null && label !== null)
            for (const look of ["graphite", "bloom", "hive", "glass", "fluent"]) {
                Preferences.theme = look
                compare(icon.pixelSize, Theme.iconLg, look + " keeps 24 px rail icons")
            }
            Preferences.theme = "fluent"
            nav.compact = true
            compare(icon.pixelSize, Theme.iconLg, "compact Fluent keeps 24 px rail icons")
            verify(label.y + label.height <= nav.implicitHeight)
        }

        // Fluent's hover highlight and translucent backdrops (Fluent, Glass)
        // have no single solid surface behind the badge, so no opaque cutout
        // ring is drawn around it (#1155).
        function test_fluent_and_glass_badges_drop_the_opaque_ring() {
            const badge = root.find(nav, "navBadge")
            verify(badge !== null)
            nav.badge = 3
            verify(badge.visible)
            mouseMove(nav, nav.width / 2, nav.height / 2)
            for (const mode of ["light", "dark"]) {
                Preferences.colorMode = mode
                for (const look of ["fluent", "glass"]) {
                    Preferences.theme = look
                    compare(badge.ring.a, 0, look + " " + mode + " has no opaque ring")
                    compare(badge.border.width, 0, look + " " + mode + " draws no border")
                }
                for (const look of ["bloom", "hive", "graphite"]) {
                    Preferences.theme = look
                    verify(badge.ring.a > 0, look + " " + mode + " keeps its cutout ring")
                    compare(badge.border.width, 2, look + " " + mode + " keeps a 2 px ring")
                }
            }
        }

        function test_only_missed_calls_are_red() {
            const badge = root.find(nav, "navBadge")
            nav.badge = 2
            for (const look of ["bloom", "hive"]) {
                Preferences.theme = look
                nav.badgeUrgent = false
                compare(badge.color, Theme.primary, look)
                nav.badgeUrgent = true
                compare(badge.color, Theme.error, look)
            }
            nav.badgeUrgent = false
        }

        function test_top_bar_gives_logo_breathing_room() {
            const logoTop = (Theme.topBarHeight - 38) / 2
            verify(logoTop >= 14, "logo tile keeps real top padding: " + logoTop)
        }
    }
}
