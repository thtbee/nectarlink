// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// This PC's players: with several, the card offers each to pick (#665).
Item {
    id: root
    width: 480
    height: 260

    NowPlaying {
        id: card
        width: 440
        deviceId: "local"
        playerId: "aimp"
        app: "AIMP"
        title: "Song"
        artist: ""
        playing: true
        duration: -1
        position: -1
        positionAt: 0
        art: ""
        canPlay: true
        canPause: true
        canNext: true
        canPrevious: true
        canSeek: false
    }

    SignalSpy { id: picked; target: card; signalName: "playerSelected" }

    function chips() {
        const found = []
        const walk = (item) => {
            for (let i = 0; i < item.children.length; i++) {
                const child = item.children[i]
                if (child.modelData !== undefined && child.modelData.id !== undefined)
                    found.push(child)
                walk(child)
            }
        }
        walk(card)
        return found
    }

    function findByObjectName(name) {
        const walk = (item) => {
            if (!item)
                return null
            if (item.objectName === name)
                return item
            const kids = item.children || []
            for (let i = 0; i < kids.length; i++) {
                const found = walk(kids[i])
                if (found)
                    return found
            }
            return null
        }
        return walk(card)
    }

    TestCase {
        name: "NowPlaying"
        when: windowShown

        function init() {
            picked.clear()
            MediaList.lastCommands = []
            MediaList.canOpenApp = false
            card.deviceId = "local"
            card.playerId = "aimp"
            card.app = "AIMP"
            card.title = "Song"
            card.artist = "Artist"
            card.expanded = false
            card.pcPlayers = []
        }

        function test_one_player_has_no_picker() {
            card.pcPlayers = [{ id: "aimp", app: "AIMP", playing: true }]
            waitForRendering(card)
            compare(root.chips().length, 0)
        }

        function test_each_player_can_be_picked() {
            card.pcPlayers = [{ id: "spotify", app: "Spotify", playing: false }, { id: "aimp", app: "AIMP", playing: true }]
            waitForRendering(card)
            const chips = root.chips().filter(c => c.visible)
            compare(chips.length, 2)
            verify(chips[1].current, "the shown player is marked")
            verify(!chips[0].current)
            mouseClick(chips[0])
            compare(picked.count, 1)
            compare(picked.signalArguments[0][0], "spotify")
        }

        function test_a_phones_player_has_no_picker() {
            card.deviceId = "abc"
            card.pcPlayers = [{ id: "spotify", app: "Spotify", playing: false }, { id: "aimp", app: "AIMP", playing: true }]
            waitForRendering(card)
            compare(root.chips().filter(c => c.visible).length, 0)
        }

        function test_open_source_app_works_for_local_pc_only() {
            MediaList.canOpenApp = true
            card.deviceId = "local"
            card.playerId = "Spotify.exe"
            card.app = "Spotify"
            waitForRendering(card)

            const openBtn = root.findByObjectName("openSourceAppBtn")
            verify(openBtn !== null && openBtn.visible)
            mouseClick(openBtn)

            const metaCol = root.findByObjectName("mediaMetaColumn")
            verify(metaCol !== null)
            mouseClick(metaCol)

            compare(MediaList.lastCommands.length, 2)
            compare(MediaList.lastCommands[0].device, "local")
            compare(MediaList.lastCommands[0].player, "Spotify.exe")
            compare(MediaList.lastCommands[0].action, "open_app")
            compare(MediaList.lastCommands[1].action, "open_app")

            card.deviceId = "phone-1"
            waitForRendering(card)
            verify(!openBtn.visible, "phone media does not offer opening a local PC app")
        }
    }
}
