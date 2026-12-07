// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// Now playing on Home (#1172): inside the phone card the player is a glass
// panel on the hero colours; as a card of its own it paints no surface, so it
// shows the card it sits on, not a second, darker card, in every theme.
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
                canSeek: false,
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

        function test_the_phone_card_keeps_its_glass_panel() {
            play()
            const player = playerOf(heroPanel)
            verify(player !== null)
            verify(player.embeddedInHero)
            verify(!player.bare)
            verify(player.color.a > 0, "a panel on the hero colours")
            verify(player.padding > 0)
        }

        function test_its_own_card_paints_no_second_surface_in_every_theme() {
            play()
            const player = playerOf(ownPanel)
            verify(player !== null)
            verify(!player.embeddedInHero, "not styled for the phone card")
            verify(player.bare)
            const rim = named(player, "cardGlassRim")
            const glow = named(player, "cardArtBackdrop")
            verify(rim !== null && glow !== null)
            for (const mode of ["light", "dark"]) {
                Preferences.colorMode = mode
                for (const theme of themes) {
                    Preferences.theme = theme
                    const where = theme + " " + mode
                    tryVerify(() => player.color.a === 0, 1000, "no fill in " + where)
                    compare(player.border.width, 0, "no border in " + where)
                    verify(!rim.visible, "no glass rim in " + where)
                    verify(!glow.visible, "no artwork glow in " + where)
                    compare(player.padding, 0, "lines up with the card's title in " + where)
                }
            }
            Preferences.colorMode = "dark"
            Preferences.amoled = true
            Preferences.theme = "bloom"
            tryVerify(() => player.color.a === 0, 1000, "no fill in AMOLED")
            compare(player.border.width, 0, "no border in AMOLED")
        }

        function test_the_artwork_glow_stays_in_the_phone_card() {
            play()
            const glow = named(playerOf(heroPanel), "cardArtBackdrop")
            verify(glow !== null)
            tryVerify(() => glow.visible, 2000, "the artwork glows inside the phone card")
        }

        function test_nothing_playing_has_no_second_surface_on_its_own_card() {
            const heroIdle = named(heroPanel, "playerIdle")
            const ownIdle = named(ownPanel, "playerIdle")
            verify(heroIdle.visible && ownIdle.visible)
            verify(heroIdle.color.a > 0, "the calm glass standby in the phone card")
            verify(heroIdle.border.width > 0)
            for (const theme of themes) {
                Preferences.theme = theme
                compare(ownIdle.color.a, 0, "no fill in " + theme)
                compare(ownIdle.border.width, 0, "no border in " + theme)
            }
        }
    }
}
