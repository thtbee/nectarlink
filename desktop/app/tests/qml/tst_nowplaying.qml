// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
        volumeSteps: false
        canSeek: false
    }

    SignalSpy { id: picked; target: card; signalName: "playerSelected" }
    SignalSpy { id: listPicked; target: card; signalName: "listPlayerPicked" }
    SignalSpy { id: moved; target: card; signalName: "playerMoved" }
    SignalSpy { id: sourcePicked; target: card; signalName: "sourceSelected" }

    // Stands in for Home, which opens the player on a large card.
    property bool bigCard: false

    // The page behind the card: counts the wheel turns that reach it.
    MouseArea {
        id: behind
        anchors.fill: parent
        z: -1
        acceptedButtons: Qt.NoButton
        property int wheels: 0
        onWheel: (wheel) => wheels++
    }

    function player(device, id, app, playing, extra) {
        const p = { id: id, app: app, playing: playing, device: device, deviceName: "", title: "", artist: "",
            art: "", canPlay: true, canPause: true }
        return Object.assign(p, extra || {})
    }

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
            listPicked.clear()
            moved.clear()
            Preferences.mediaView = "player"
            Preferences.mediaLayout = "compact"
            Preferences.mediaShowOpenApp = true
            Preferences.skipSeconds = 10
            Preferences.mediaActiveAtBottom = false
            Preferences.mediaSolidColour = false
            Preferences.mediaPlayerOrder = "auto"
            card.chipFocusAfterMove = ""
            Preferences.seed = ""
            Preferences.theme = "bloom"
            card.art = ""
            card.allPlayers = []
            card.hasMultipleSources = false
            MediaList.lastCommands = []
            MediaList.canOpenApp = false
            card.deviceId = "local"
            card.playerId = "aimp"
            card.app = "AIMP"
            card.title = "Song"
            card.artist = "Artist"
            card.expandedChoice = null
            card.expanded = Qt.binding(() => Preferences.mediaLayout === "full")
            card.pcPlayers = []
            card.duration = -1
            card.position = -1
            card.playing = true
            card.canSeek = false
        }

        // The card's height animates; give it time to settle.
        function settledHeight() {
            waitForRendering(card, 500)
            wait(400)
            return card.height
        }

        function findSlider(item) {
            for (let i = 0; i < item.children.length; i++) {
                const child = item.children[i]
                if (child.Accessible.role === Accessible.Slider && child.Accessible.name === "Playback position")
                    return child
                const found = findSlider(child)
                if (found)
                    return found
            }
            return null
        }

        // A source with no progress bar keeps the same height as one with it,
        // so the buttons don't move when switching between them (#864).
        function test_a_narrow_player_keeps_the_source_switch_to_its_icons() {
            card.hasMultipleSources = true
            const word = findByObjectName("sourceWordPhone")
            const header = findByObjectName("playerHeader")
            card.width = 900
            waitForRendering(card, 500)
            verify(header.sourceWords && word.visible, "room for the words")
            card.width = 250
            waitForRendering(card, 500)
            verify(!header.sourceWords && !word.visible, "icons only, nothing runs under the buttons")
            card.width = 440
            card.hasMultipleSources = false
        }

        // With every header button showing, the extras step aside so the
        // Phone / PC switch is never cut off under them (#1207).
        function test_a_narrow_player_never_cuts_off_the_source_switch() {
            card.hasMultipleSources = true
            const header = findByObjectName("playerHeader")
            const pill = findByObjectName("sourcePill")
            const actions = findByObjectName("headerActions")
            const artwork = findByObjectName("artworkSyncBtn")
            card.width = 900
            waitForRendering(card, 500)
            verify(!header.extrasStepAside, "room for everything")
            const artworkShown = artwork.visible
            let steppedAside = false
            for (const w of [320, 250, 200, 170]) {
                card.width = w
                waitForRendering(card, 500)
                const pillRight = pill.mapToItem(header, pill.width, 0).x
                const actionsLeft = actions.mapToItem(header, 0, 0).x
                verify(pillRight <= actionsLeft, "at " + w + ": switch ends at " + pillRight + ", buttons start at " + actionsLeft)
                steppedAside = steppedAside || header.extrasStepAside
            }
            verify(steppedAside, "the extras stepped aside when it got tight")
            verify(!artwork.visible, "the artwork button among them")
            card.width = 900
            waitForRendering(card, 500)
            compare(artwork.visible, artworkShown, "and comes back with room")
            card.width = 440
            card.hasMultipleSources = false
        }

        function test_no_progress_bar_keeps_the_layout_data() {
            return [{ tag: "compact", expanded: false }, { tag: "expanded", expanded: true }]
        }
        function test_no_progress_bar_keeps_the_layout(data) {
            card.expanded = data.expanded
            const slider = findSlider(card)
            verify(slider !== null)
            const without = settledHeight()
            verify(!slider.visible, "no bar without a length")
            card.duration = 200000
            card.position = 1000
            const withBar = settledHeight()
            verify(slider.visible, "the bar shows with a length")
            compare(withBar, without)
        }

        function test_one_player_has_no_picker() {
            card.pcPlayers = [{ id: "aimp", app: "AIMP", playing: true }]
            waitForRendering(card, 500)
            compare(root.chips().length, 0)
        }

        function test_each_player_can_be_picked() {
            card.pcPlayers = [{ id: "spotify", app: "Spotify", playing: false }, { id: "aimp", app: "AIMP", playing: true }]
            waitForRendering(card, 500)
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
            waitForRendering(card, 500)
            compare(root.chips().filter(c => c.visible).length, 0)
        }

        function test_open_source_app_works_for_local_pc_only() {
            MediaList.canOpenApp = true
            card.deviceId = "local"
            card.playerId = "Spotify.exe"
            card.app = "Spotify"
            waitForRendering(card, 500)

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
            waitForRendering(card, 500)
            verify(!openBtn.visible, "phone media does not offer opening a local PC app")
        }

        // Player order (#910): in a custom order the buttons can be moved.
        function threeChips() {
            card.pcPlayers = [{ id: "spotify", app: "Spotify", playing: false }, { id: "aimp", app: "AIMP", playing: true },
                { id: "vlc", app: "VLC", playing: false }]
            waitForRendering(card, 500)
            return root.chips().filter(c => c.visible)
        }

        function test_buttons_stay_put_unless_the_order_is_custom() {
            const chips = threeChips()
            chips[0].forceActiveFocus()
            keyClick(Qt.Key_Right, Qt.ControlModifier)
            compare(moved.count, 0)
            mouseDrag(chips[0], 10, 12, 200, 0)
            compare(moved.count, 0, "no drag in automatic order")
            compare(chips[0].Accessible.description, "")
        }

        function test_ctrl_and_an_arrow_move_a_button() {
            Preferences.mediaPlayerOrder = "custom"
            const chips = threeChips()
            verify(chips[1].Accessible.description.length > 0, "says how to move it")
            chips[1].forceActiveFocus()
            keyClick(Qt.Key_Right, Qt.ControlModifier)
            compare(moved.count, 1)
            compare(moved.signalArguments[0][0], "aimp")
            compare(moved.signalArguments[0][1], 2)
            keyClick(Qt.Key_Left, Qt.ControlModifier)
            compare(moved.signalArguments[1][1], 0)
            chips[0].forceActiveFocus()
            keyClick(Qt.Key_Left, Qt.ControlModifier)
            compare(moved.count, 2, "the first can't go further left")
        }

        function test_dragging_a_button_moves_it() {
            Preferences.mediaPlayerOrder = "custom"
            const chips = threeChips()
            const last = chips[2]
            // From the first button to past the last one.
            mouseDrag(chips[0], 10, 12, last.x + last.width - chips[0].x + 10, 0)
            compare(moved.count, 1)
            compare(moved.signalArguments[0][0], "spotify")
            compare(moved.signalArguments[0][1], 2)
            compare(picked.count, 0, "a drag doesn't pick")
        }

        // Plain Now playing (#909): no artwork glow, the app's colours.
        function test_plain_hides_the_artwork_glow() {
            card.art = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEUlEQVR4nGP4v4DhPwgzwBgAX4oKeUfxrOMAAAAASUVORK5CYII="
            const glow = root.findByObjectName("cardArtBackdrop")
            verify(glow !== null)
            tryVerify(() => glow.visible, 2000, "the artwork glows behind the card")
            Preferences.mediaSolidColour = true
            verify(!glow.visible, "plain: no glow")
            Preferences.mediaSolidColour = false
            verify(glow.visible)
        }

        function test_plain_keeps_the_artwork_sync_button_only_to_turn_it_off() {
            const sync = root.findByObjectName("artworkSyncBtn")
            verify(sync.visible)
            Preferences.mediaSolidColour = true
            verify(!sync.visible)
            Preferences.seed = "artwork"
            verify(sync.visible, "still there to turn the artwork colours off")
        }

        // The all-players list (#869).
        function listRows() {
            const list = root.findByObjectName("otherPlayersList")
            verify(list !== null)
            const rows = []
            for (let i = 0; i < list.count; i++) {
                const row = list.itemAtIndex(i)
                if (row)
                    rows.push(row)
            }
            return rows
        }

        function test_one_player_offers_no_list() {
            card.allPlayers = [root.player("local", "aimp", "AIMP", true)]
            waitForRendering(card, 500)
            verify(!root.findByObjectName("playersListBtn").visible)
            Preferences.mediaView = "list"
            verify(!card.listView, "with one player the card stays a single player")
        }

        function test_the_view_is_remembered() {
            card.allPlayers = [root.player("local", "aimp", "AIMP", true), root.player("phone-1", "com.music", "Music", false)]
            waitForRendering(card, 500)
            const button = root.findByObjectName("playersListBtn")
            verify(button.visible)
            mouseClick(button)
            compare(Preferences.mediaView, "list")
            verify(card.listView)
            mouseClick(button)
            compare(Preferences.mediaView, "player")
        }

        function test_the_list_shows_every_other_player_playing_first() {
            card.allPlayers = [
                root.player("phone-1", "com.music", "Music", false, { title: "Phone song", deviceName: "Pixel" }),
                root.player("local", "aimp", "AIMP", true),
                root.player("local", "vlc", "VLC", false),
                root.player("local", "spotify", "Spotify", true, { title: "PC song" })
            ]
            Preferences.mediaView = "list"
            waitForRendering(card, 500)
            compare(card.otherPlayers.map(p => p.id), ["spotify", "com.music", "vlc"])
            const rows = listRows()
            compare(rows.length, 3)
            compare(rows[0].name, "PC song")
            compare(rows[0].where, "This PC")
            compare(rows[1].where, "Pixel")
            compare(rows[2].name, "VLC", "no title: the app's name")
            verify(rows[1].Accessible.name.indexOf("Music on Pixel") >= 0)
        }

        function test_rows_are_updated_in_place() {
            card.allPlayers = [root.player("local", "aimp", "AIMP", true), root.player("phone-1", "com.music", "Music", false, { title: "One" })]
            Preferences.mediaView = "list"
            waitForRendering(card, 500)
            const before = listRows()[0]
            compare(before.name, "One")
            card.allPlayers = [root.player("local", "aimp", "AIMP", true), root.player("phone-1", "com.music", "Music", false, { title: "Two" })]
            waitForRendering(card, 500)
            const after = listRows()[0]
            verify(after === before, "the same row, not a new one")
            compare(after.name, "Two")
        }

        // A plain wheel turn over the Phone/PC switch scrolls the page; a
        // sideways or Shift turn switches the source.
        function test_plain_wheel_over_the_source_switch_reaches_the_page() {
            card.hasMultipleSources = true
            waitForRendering(card, 500)
            verify(card.sourceSwitch)
            behind.wheels = 0
            sourcePicked.clear()
            mouseWheel(card, card.width / 2, 12, 0, -120)
            compare(behind.wheels, 1, "a plain turn goes on to the page")
            compare(sourcePicked.count, 0)
            mouseWheel(card, card.width / 2, 12, 0, 120, Qt.NoButton, Qt.ShiftModifier)
            compare(behind.wheels, 1, "Shift with the wheel stays on the card")
            compare(sourcePicked.count, 1)
            compare(sourcePicked.signalArguments[0][0], "phone")
        }

        function test_list_view_hides_chips_and_source_switch() {
            card.hasMultipleSources = true
            card.pcPlayers = [{ id: "spotify", app: "Spotify", playing: false }, { id: "aimp", app: "AIMP", playing: true }]
            card.allPlayers = [root.player("phone-1", "com.music", "Music", true), root.player("local", "spotify", "Spotify", false),
                root.player("local", "aimp", "AIMP", true)]
            waitForRendering(card, 500)
            verify(card.sourceSwitch)
            compare(root.chips().filter(c => c.visible).length, 2)
            Preferences.mediaView = "list"
            waitForRendering(card, 500)
            verify(!card.sourceSwitch, "the list replaces the Phone/PC switch")
            compare(root.chips().filter(c => c.visible).length, 0)
        }

        function test_picking_a_row_makes_it_the_main_player() {
            card.allPlayers = [root.player("local", "aimp", "AIMP", true), root.player("phone-1", "com.music", "Music", false)]
            Preferences.mediaView = "list"
            waitForRendering(card, 500)
            const row = listRows()[0]
            mouseClick(row, 60, row.height / 2)
            compare(listPicked.count, 1)
            compare(listPicked.signalArguments[0][0], "phone-1")
            compare(listPicked.signalArguments[0][1], "com.music")
            compare(MediaList.lastCommands.length, 0, "picking a row sends no command")
        }

        function test_a_rows_play_button_sends_play_for_that_player() {
            card.allPlayers = [root.player("local", "aimp", "AIMP", true), root.player("phone-1", "com.music", "Music", false),
                root.player("local", "radio", "Radio", true, { canPause: false })]
            Preferences.mediaView = "list"
            waitForRendering(card, 500)
            const rows = listRows()
            const findButton = (row) => {
                const walk = (item) => {
                    if (item.objectName === "rowPlayButton")
                        return item
                    for (let i = 0; i < item.children.length; i++) {
                        const found = walk(item.children[i])
                        if (found)
                            return found
                    }
                    return null
                }
                return walk(row)
            }
            // Radio plays first but can't pause: its button is off.
            compare(rows[0].playerId, "radio")
            verify(!findButton(rows[0]).enabled)
            const play = findButton(rows[1])
            compare(play.label, "Play Music")
            mouseClick(play)
            compare(MediaList.lastCommands.length, 1)
            compare(MediaList.lastCommands[0].device, "phone-1")
            compare(MediaList.lastCommands[0].player, "com.music")
            compare(MediaList.lastCommands[0].action, "play")
            compare(listPicked.count, 0, "the button doesn't also pick the row")
        }

        // #1105: hiding the Open app header button keeps cover/title clicks working.
        function test_hiding_open_app_button_keeps_cover_and_title_clickable() {
            MediaList.canOpenApp = true
            card.deviceId = "local"
            card.playerId = "Spotify.exe"
            card.app = "Spotify"
            Preferences.mediaShowOpenApp = false
            waitForRendering(card, 500)

            const openBtn = root.findByObjectName("openSourceAppBtn")
            verify(openBtn !== null && !openBtn.visible, "header button hidden when setting is off")

            const metaCol = root.findByObjectName("mediaMetaColumn")
            verify(metaCol !== null)
            mouseClick(metaCol)
            compare(MediaList.lastCommands.length, 1)
            compare(MediaList.lastCommands[0].action, "open_app")
        }

        // An iPhone's volume goes in steps, over Bluetooth: two buttons and no level.
        function test_an_iphones_volume_goes_in_steps() {
            Preferences.mediaLayout = "controls"
            waitForRendering(card, 500)
            const steps = root.findByObjectName("volumeSteps")
            verify(!steps.visible)
            card.volumeSteps = true
            tryVerify(() => steps.visible && steps.width > 0)
            const before = MediaList.lastCommands.length
            root.findByObjectName("volumeUp").clicked()
            root.findByObjectName("volumeDown").clicked()
            compare(MediaList.lastCommands.slice(before).map(c => c.action), ["volume_up", "volume_down"])
            card.volumeSteps = false
            Preferences.mediaLayout = "compact"
            waitForRendering(card, 500)
        }

        // #1106: Controls layout shows 5 transport buttons without the volume bar.
        function test_controls_layout_shows_extra_buttons_without_volume() {
            Preferences.mediaLayout = "controls"
            waitForRendering(card, 500)

            const compact = root.findByObjectName("compactMediaControls")
            const expanded = root.findByObjectName("expandedMediaControls")
            const volumeRow = root.findByObjectName("mediaVolumeRow")
            const chevron = root.findByObjectName("expandMediaBtn")
            verify(compact !== null && !compact.visible, "compact row hidden in Controls layout")
            verify(expanded !== null && expanded.visible, "5-button transport row shown by default")
            verify(volumeRow !== null && !volumeRow.visible, "volume bar omitted in Controls layout")

            mouseClick(chevron)
            waitForRendering(card, 500)
            verify(volumeRow.visible, "chevron reveals volume bar")

            mouseClick(chevron)
            waitForRendering(card, 500)
            verify(!volumeRow.visible && expanded.visible, "chevron returns to Controls layout")

            Preferences.mediaLayout = "full"
            waitForRendering(card, 500)
            verify(expanded.visible && volumeRow.visible, "Full layout opens with volume bar")
        }

        // The skip buttons go as far as Skip by says, like the tray icons' skips.
        function test_the_skip_buttons_go_as_far_as_skip_by() {
            Preferences.mediaLayout = "controls"
            card.playing = false
            card.canSeek = true
            card.duration = 200000
            card.position = 60000
            waitForRendering(card, 500)
            const back = root.findByObjectName("rewindButton")
            const forward = root.findByObjectName("forwardButton")
            compare(back.label, "Rewind 10 seconds")
            const seeks = () => MediaList.lastCommands.map((c) => [c.action, c.positionMs])

            Preferences.skipSeconds = 30
            compare(back.label, "Rewind 30 seconds")
            compare(forward.label, "Forward 30 seconds")
            mouseClick(forward)
            compare(seeks(), [["seek", 90000]])
            // The next one counts from there, not from what the player last said.
            mouseClick(forward)
            compare(seeks()[1], ["seek", 120000])
            mouseClick(back)
            compare(seeks()[2], ["seek", 90000])
        }

        function test_a_skip_never_becomes_the_next_track() {
            Preferences.mediaLayout = "controls"
            Preferences.skipSeconds = 30
            card.playing = false
            card.canSeek = true
            card.duration = 200000
            card.position = 190000
            waitForRendering(card, 500)
            const forward = root.findByObjectName("forwardButton")
            mouseClick(forward)
            compare(MediaList.lastCommands.length, 1)
            compare(MediaList.lastCommands[0].positionMs, 199000)
            mouseClick(forward)
            compare(MediaList.lastCommands.length, 1, "it's at the end already")
        }

        // A layout change and the chevron leave the parent's binding of
        // `expanded` in place: resizing the Home card still opens and closes
        // the player afterwards.
        function test_layout_change_keeps_the_parents_expanded_binding() {
            root.bigCard = false
            card.expanded = Qt.binding(() => root.bigCard || Preferences.mediaLayout === "full")
            const volumeRow = root.findByObjectName("mediaVolumeRow")
            verify(volumeRow !== null)
            verify(!card.expandedShown)

            Preferences.mediaLayout = "full"
            verify(card.expandedShown, "the Full layout opens the player")
            Preferences.mediaLayout = "compact"
            verify(!card.expandedShown)

            root.bigCard = true
            verify(card.expanded && card.expandedShown, "a large card still opens the player")
            waitForRendering(card, 500)
            verify(volumeRow.visible)
            root.bigCard = false
            verify(!card.expanded && !card.expandedShown, "and a smaller one closes it")

            // The chevron flips what shows without writing `expanded`...
            card.toggleExpanded()
            verify(card.expandedShown)
            verify(!card.expanded)
            // ...and the next resize applies again.
            root.bigCard = true
            verify(card.expandedShown)
            card.toggleExpanded()
            verify(!card.expandedShown)
            root.bigCard = false
            verify(!card.expandedShown)
            root.bigCard = true
            verify(card.expandedShown, "the binding still drives the card")
            root.bigCard = false
        }

        // #1109: Active player at bottom places other players above it in list view.
        function test_active_player_at_bottom_reorders_sections_and_rows() {
            card.allPlayers = [
                root.player("local", "aimp", "AIMP", true),
                root.player("local", "spotify", "Spotify", true, { title: "Playing other" }),
                root.player("local", "vlc", "VLC", false, { title: "Paused other" })
            ]
            Preferences.mediaView = "list"
            waitForRendering(card, 500)

            const activeSec = root.findByObjectName("activePlayerSection")
            const otherSec = root.findByObjectName("otherPlayersSection")
            verify(activeSec !== null && otherSec !== null && otherSec.visible)
            verify(activeSec.y < otherSec.y, "default puts active player on top")
            compare(card.otherPlayers.map(p => p.id), ["spotify", "vlc"])

            Preferences.mediaActiveAtBottom = true
            waitForRendering(card, 500)
            verify(otherSec.y < activeSec.y, "reversed puts other players above the active player")
            compare(card.otherPlayers.map(p => p.id), ["vlc", "spotify"], "playing other sits closest to active")
        }

        function test_source_pager_dots_are_keyboard_operable_and_accessible() {
            card.hasMultipleSources = true
            card.deviceId = "local"
            waitForRendering(card, 500)

            const phoneDot = root.findByObjectName("sourceDotPhone")
            const pcDot = root.findByObjectName("sourceDotPc")
            verify(phoneDot !== null && pcDot !== null)
            verify(phoneDot.visible && pcDot.visible)
            for (const dot of [phoneDot, pcDot]) {
                const at = dot.mapToItem(card, 0, 0)
                verify(at.y >= 0 && at.y + dot.height <= card.height, "the dots fit in the card")
            }
            verify(phoneDot.activeFocusOnTab && pcDot.activeFocusOnTab)
            compare(phoneDot.Accessible.role, Accessible.Button)
            compare(phoneDot.Accessible.name, "Show phone media")
            verify(phoneDot.Accessible.checkable && !phoneDot.Accessible.checked)
            compare(pcDot.Accessible.role, Accessible.Button)
            compare(pcDot.Accessible.name, "Show PC media")
            verify(pcDot.Accessible.checkable && pcDot.Accessible.checked)

            sourcePicked.clear()
            phoneDot.forceActiveFocus()
            keyClick(Qt.Key_Return)
            compare(sourcePicked.count, 1)
            compare(sourcePicked.signalArguments[0][0], "phone")

            card.deviceId = "phone-1"
            verify(phoneDot.Accessible.checked && !pcDot.Accessible.checked)
            pcDot.forceActiveFocus()
            keyClick(Qt.Key_Space)
            compare(sourcePicked.count, 2)
            compare(sourcePicked.signalArguments[1][0], "local")

            card.deviceId = "local"
            phoneDot.Accessible.pressAction()
            compare(sourcePicked.count, 3)
            compare(sourcePicked.signalArguments[2][0], "phone")
        }
    }
}
