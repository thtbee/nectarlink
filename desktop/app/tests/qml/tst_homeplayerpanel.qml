// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Now playing on Home (#1172): both inside the phone card and as a card of its
// own it paints no surface, so it shows the card it sits on, not a second,
// darker card, in every theme.
Item {
    id: root
    width: 900
    height: 600

    NowPlayingSelection {
        id: pick
        phoneDevice: "phone1"
    }

    Row {
        spacing: 20

        // As in the phone card.
        HomePlayerPanel {
            id: heroPanel
            width: 420
            media: pick
        }
        // As the Now playing card of its own.
        HomePlayerPanel {
            id: ownPanel
            width: 420
            media: pick
            ownCard: true
        }
    }

    TestCase {
        name: "HomePlayerPanel"
        when: windowShown

        readonly property var themes: ["bloom", "hive", "graphite", "glass", "fluent"]

        function cleanup() {
            MediaList.clear()
            MediaList.revision += 1
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Preferences.amoled = false
            Preferences.mediaSolidColour = false
        }

        function play() {
            MediaList.append({
                deviceId: "phone1",
                playerId: "spotify",
                app: "Spotify",
                title: "Song",
                artist: "Artist",
                art: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEUlEQVR4nGP4v4DhPwgzwBgAX4oKeUfxrOMAAAAASUVORK5CYII=",
                playing: true,
                canPlay: true,
                canPause: true,
                canNext: true,
                canPrevious: true,
                canSeek: false, volumeSteps: false,
                duration: -1,
                position: -1,
                positionAt: 0
            })
            MediaList.revision += 1
        }

        function find(item, test) {
            if (!item)
                return null
            if (test(item))
                return item
            const kids = item.children || []
            for (let i = 0; i < kids.length; i++) {
                const found = find(kids[i], test)
                if (found)
                    return found
            }
            return null
        }
        // The player the panel shows (a NowPlaying: it has embeddedInHero).
        function playerOf(panel) {
            const shown = () => find(panel, (item) => item.embeddedInHero !== undefined && item.visible)
            tryVerify(() => shown() !== null, 2000, "the player shows")
            return shown()
        }
        function named(item, name) {
            return find(item, (child) => child.objectName === name)
        }

        function test_neither_home_panel_paints_a_second_surface_in_any_theme() {
            play()
            const panels = [
                { name: "phone card", item: heroPanel },
                { name: "own card", item: ownPanel }
            ]
            for (const entry of panels) {
                const player = playerOf(entry.item)
                verify(player !== null, entry.name)
                verify(!player.embeddedInHero, entry.name + " does not paint a nested hero box")
                verify(player.bare, entry.name + " sits bare on its card")
                const rim = named(player, "cardGlassRim")
                const glow = named(player, "cardArtBackdrop")
                verify(rim !== null && glow !== null, entry.name)
                for (const mode of ["light", "dark"]) {
                    Preferences.colorMode = mode
                    for (const theme of themes) {
                        Preferences.theme = theme
                        const where = entry.name + " in " + theme + " " + mode
                        tryVerify(() => player.color.a === 0, 1000, "no fill for " + where)
                        compare(player.border.width, 0, "no border for " + where)
                        verify(!rim.visible, "no glass rim for " + where)
                        verify(!glow.visible, "no artwork glow for " + where)
                        compare(player.padding, 0, "no extra inset for " + where)
                    }
                }
                Preferences.colorMode = "dark"
                Preferences.amoled = true
                Preferences.theme = "bloom"
                tryVerify(() => player.color.a === 0, 1000, "no fill in AMOLED for " + entry.name)
                compare(player.border.width, 0, "no border in AMOLED for " + entry.name)
                Preferences.amoled = false
            }
        }

        function test_nothing_playing_has_no_second_surface_on_either_card() {
            const heroIdle = named(heroPanel, "playerIdle")
            const ownIdle = named(ownPanel, "playerIdle")
            verify(heroIdle.visible && ownIdle.visible)
            for (const mode of ["light", "dark"]) {
                Preferences.colorMode = mode
                for (const theme of themes) {
                    Preferences.theme = theme
                    compare(heroIdle.color.a, 0, "phone card idle has no fill in " + theme + " " + mode)
                    compare(heroIdle.border.width, 0, "phone card idle has no border in " + theme + " " + mode)
                    compare(ownIdle.color.a, 0, "own card idle has no fill in " + theme + " " + mode)
                    compare(ownIdle.border.width, 0, "own card idle has no border in " + theme + " " + mode)
                }
            }
        }
    }
}
