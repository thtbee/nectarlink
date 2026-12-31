// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Which player Now playing shows, and the list's picks (#869).
Item {
    id: root

    NowPlayingSelection {
        id: sel
        phoneDevice: "phone"
    }

    function add(device, player, app, playing) {
        MediaList.append({
            deviceId: device,
            playerId: player,
            app: app,
            title: app + " song",
            artist: "",
            playing: playing,
            duration: -1,
            position: -1,
            positionAt: 0,
            art: "",
            canPlay: true,
            canPause: true,
            canNext: true,
            canPrevious: true,
            volumeSteps: false,
            canSeek: false
        })
        MediaList.revision++
    }

    function setPlaying(row, playing) {
        MediaList.setProperty(row, "playing", playing)
        MediaList.revision++
    }

    TestCase {
        name: "NowPlayingSelection"

        function init() {
            MediaList.clear()
            MediaList.revision++
            MediaList.remembered = ""
            sel.pickedLocalPlayer = ""
            sel.pickedPhone = ""
            sel.preferredMediaSource = ""
            sel.phoneDevice = "phone"
            Preferences.mediaPlayerOrder = "auto"
            Preferences.mediaPlayerCustomOrder = "[]"
        }

        // The order of this PC's player buttons (#910).
        function players(names) {
            return names.map(n => ({ id: n.toLowerCase() + ".exe", app: n, playing: false }))
        }

        function test_automatic_keeps_the_systems_order() {
            const list = players(["spotifast", "AIMP", "VLC"])
            compare(sel.ordered(list, "auto", []).map(p => p.app), ["spotifast", "AIMP", "VLC"])
        }

        function test_a_to_z_ignores_case() {
            const list = players(["spotifast", "AIMP", "vlc", "Brave"])
            compare(sel.ordered(list, "alphabetical", []).map(p => p.app), ["AIMP", "Brave", "spotifast", "vlc"])
        }

        function test_custom_puts_the_arranged_first_and_the_rest_after() {
            const list = players(["spotifast", "AIMP", "VLC", "Brave"])
            compare(sel.ordered(list, "custom", ["vlc.exe", "aimp.exe"]).map(p => p.app), ["VLC", "AIMP", "spotifast", "Brave"])
            compare(sel.ordered(list, "custom", []).map(p => p.app), ["spotifast", "AIMP", "VLC", "Brave"], "nothing arranged yet")
        }

        function test_the_buttons_follow_the_chosen_order() {
            root.add("local", "spotifast.exe", "spotifast", true)
            root.add("local", "aimp.exe", "AIMP", false)
            compare(sel.pcPlayers.map(p => p.app), ["spotifast", "AIMP"])
            Preferences.mediaPlayerOrder = "alphabetical"
            compare(sel.pcPlayers.map(p => p.app), ["AIMP", "spotifast"])
        }

        function test_moving_a_player_remembers_the_closed_ones_after() {
            Preferences.mediaPlayerOrder = "custom"
            Preferences.mediaPlayerCustomOrder = JSON.stringify(["brave.exe", "aimp.exe"])
            root.add("local", "spotifast.exe", "spotifast", false)
            root.add("local", "aimp.exe", "AIMP", false)
            root.add("local", "vlc.exe", "VLC", false)
            compare(sel.pcPlayers.map(p => p.app), ["AIMP", "spotifast", "VLC"])
            sel.moveLocalPlayer("vlc.exe", 0)
            compare(JSON.parse(Preferences.mediaPlayerCustomOrder), ["vlc.exe", "aimp.exe", "spotifast.exe", "brave.exe"])
            compare(sel.pcPlayers.map(p => p.app), ["VLC", "AIMP", "spotifast"])
        }

        function test_arranging_never_moves_the_pick() {
            root.add("local", "spotifast.exe", "spotifast", true)
            root.add("local", "aimp.exe", "AIMP", true)
            sel.pick("local", "aimp.exe")
            Preferences.mediaPlayerOrder = "alphabetical"
            compare(sel.pickedLocalPlayer, "aimp.exe")
        }

        function test_every_player_is_listed_phones_first() {
            root.add("local", "aimp", "AIMP", false)
            root.add("phone-1", "com.music", "Music", true)
            root.add("local", "vlc", "VLC", true)
            compare(sel.allPlayers.map(p => p.device + "/" + p.id), ["phone-1/com.music", "local/aimp", "local/vlc"])
        }

        function test_a_second_phone_player_can_be_picked() {
            root.add("phone-1", "com.music", "Music", true)
            root.add("phone-1", "com.podcasts", "Podcasts", false)
            compare(sel.activeMediaRow, 0)
            sel.pick("phone-1", "com.podcasts")
            compare(sel.phoneMediaRow, 1)
            compare(sel.activeMediaRow, 1)
        }

        function test_picking_a_pc_player_switches_to_this_pc() {
            root.add("phone-1", "com.music", "Music", true)
            root.add("local", "aimp", "AIMP", false)
            root.add("local", "vlc", "VLC", false)
            compare(sel.activeMediaRow, 0)
            sel.pick("local", "vlc")
            compare(sel.preferredMediaSource, "local")
            compare(sel.activeMediaRow, 2)
        }

        function test_another_player_starting_clears_the_pick() {
            root.add("phone-1", "com.music", "Music", false)
            root.add("phone-1", "com.podcasts", "Podcasts", false)
            sel.pick("phone-1", "com.podcasts")
            compare(sel.phoneMediaRow, 1)
            root.setPlaying(0, true)
            compare(sel.pickedPhone, "", "the card follows the one that started")
            compare(sel.phoneMediaRow, 0)
        }

        function test_a_pick_on_another_phone_is_ignored_on_a_phones_home() {
            sel.phoneDevice = "phone-1"
            root.add("phone-1", "com.music", "Music", false)
            root.add("phone-2", "com.other", "Other", false)
            sel.pickedPhone = "phone-2|com.other"
            compare(sel.phoneMediaRow, 0, "Home of phone-1 shows only phone-1's players")
            compare(sel.allPlayers.length, 1)
        }

        // #1083: with nothing playing, the card shows the player the tray acts on.
        function test_the_card_follows_the_player_the_tray_remembers() {
            root.add("phone-1", "com.music", "Music", false)
            root.add("local", "youtube", "YouTube", false)
            root.add("local", "spotify", "Spotify", false)
            compare(sel.activeMediaRow, 0)
            MediaList.remembered = "local|spotify"
            compare(sel.pickedLocalPlayer, "spotify")
            compare(sel.preferredMediaSource, "local")
            compare(sel.activeMediaRow, 2)
            MediaList.remembered = "phone-1|com.music"
            compare(sel.pickedPhone, "phone-1|com.music")
            compare(sel.activeMediaRow, 0)
        }

        function test_picking_on_the_card_tells_the_tray() {
            root.add("local", "youtube", "YouTube", false)
            root.add("local", "spotify", "Spotify", false)
            sel.pick("local", "spotify")
            compare(MediaList.remembered, "local|spotify")
            sel.pickedLocalPlayer = "youtube"
            compare(MediaList.remembered, "local|youtube", "a player button on the card picks too")
            sel.pick("phone-1", "com.music")
            compare(MediaList.remembered, "phone-1|com.music")
        }

        function test_a_player_remembered_on_another_phone_is_ignored_on_a_phones_home() {
            sel.phoneDevice = "phone-1"
            root.add("phone-1", "com.music", "Music", false)
            root.add("phone-2", "com.other", "Other", false)
            MediaList.remembered = "phone-2|com.other"
            compare(sel.pickedPhone, "")
            compare(sel.phoneMediaRow, 0)
        }
    }
}
