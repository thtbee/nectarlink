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

    function findButton(name) {
        const walk = (item) => {
            if (!item)
                return null
            if (item.visible && item.Accessible && item.Accessible.name === name)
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
            card.deviceId = "local"
            card.pcPlayers = []
            card.expanded = false
            card.duration = -1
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

        function test_height_stays_consistent_without_progress_bar() {
            for (const isExpanded of [false, true]) {
                card.expanded = isExpanded
                card.duration = 180000
                tryCompare(card, "height", card.implicitHeight)
                waitForRendering(card)
                const withProgressHeight = card.implicitHeight
                const pauseWithProgress = root.findButton("Pause")
                verify(pauseWithProgress !== null)
                const withProgressY = pauseWithProgress.mapToItem(card, 0, 0).y

                for (const missing of [-1, 0]) {
                    card.duration = missing
                    waitForRendering(card)
                    compare(card.implicitHeight, withProgressHeight)
                    compare(root.findButton("Pause").mapToItem(card, 0, 0).y, withProgressY)
                }
            }
        }
    }
}
