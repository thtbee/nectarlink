// SPDX-License-Identifier: GPL-3.0-or-later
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
            sel.pickedLocalPlayer = ""
            sel.pickedPhone = ""
            sel.preferredMediaSource = ""
            sel.phoneDevice = "phone"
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
    }
}
