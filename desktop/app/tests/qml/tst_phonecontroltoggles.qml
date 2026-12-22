// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// Home's Phone controls: this PC's three toggles (Phone as speaker, Play on
// phone, Phone sound on this PC) sit beside the phone's own as the same
// small toggles, on one grid, as HomePage lays them out. Each turns on and
// off as its switch did, says why while it can't be used, and works from
// the keyboard and for screen readers.
//
// Off screen there are no fonts: every character is an 11 px box, so the
// short names are cut and the tests read the accessible names.
Item {
    id: root
    width: 640
    height: 400

    property var chosen: ["dnd", "wifi", "speaker", "playOnPhone", "phoneSound"]
    property var dndFeature: ({ state: "available" })
    property bool dndOn: false
    property int dndClicks: 0
    // What each press asked the phone for, as Home's runToggle sends it.
    property var dndAsked: []
    property int lockedClicks: 0

    MediaHandoffToggles {
        id: handoff
        deviceId: "pixel"
        deviceName: "Pixel"
        online: true
        soundFeatureState: "available"
    }

    QuickActionStrip {
        id: strip
        x: 10
        y: 10
        width: 268
        minTileWidth: Math.round(60 * Math.max(1, Theme.textScale))
        model: root.chosen.filter(t => !handoff.owns(t) || handoff.shows(t))
        delegate: QuickToggleButton {
            required property string modelData
            readonly property string toggleId: modelData
            width: strip.tileWidth
            height: strip.tileHeight
            iconPath: handoff.owns(modelData) ? handoff.icon(modelData) : Icons.moon
            shortTitle: handoff.owns(modelData) ? handoff.shortTitle(modelData) : modelData
            label: handoff.owns(modelData) ? handoff.label(modelData) : modelData
            active: handoff.owns(modelData) ? handoff.on(modelData) : root.dndOn
            feature: handoff.owns(modelData) ? ({ state: "available" }) : root.dndFeature
            reason: handoff.reason(modelData)
            detail: handoff.detail(modelData)
            onLockedClicked: root.lockedClicks++
            // As Home does: act on what it showed before the press.
            onClicked: (wasActive) => {
                if (handoff.owns(modelData)) {
                    handoff.set(modelData, !wasActive)
                } else {
                    root.dndClicks++
                    root.dndAsked = root.dndAsked.concat([!wasActive])
                }
            }
        }
    }

    TestCase {
        name: "PhoneControlToggles"
        when: windowShown

        function init() {
            Preferences.theme = "bloom"
            Preferences.textSize = 100
            Preferences.streamPcAudioToPhone = false
            MediaList.playOnPhoneState = "off"
            MediaList.playOnPhoneName = "Pixel"
            MediaList.canPlayOnPhone = true
            MediaList.phoneSoundStates = ({})
            MediaList.lastPlayOnPhone = null
            MediaList.lastPhoneSound = null
            MediaList.revision++
            handoff.online = true
            handoff.soundFeatureState = "available"
            root.dndFeature = ({ state: "available" })
            root.dndOn = false
            root.dndClicks = 0
            root.dndAsked = []
            root.lockedClicks = 0
            strip.width = 268
            root.chosen = ["dnd", "wifi", "speaker", "playOnPhone", "phoneSound"]
            tryCompare(strip, "count", 5)
            // A press the last test left waiting on the phone ends here.
            for (const t of tiles())
                t.reject("")
            waitForRendering(strip, 500)
        }

        function cleanup() {
            Preferences.theme = "bloom"
            Preferences.streamPcAudioToPhone = false
            MediaList.playOnPhoneState = "off"
            MediaList.canPlayOnPhone = false
            MediaList.playOnPhoneName = ""
            MediaList.phoneSoundStates = ({})
            MediaList.revision++
        }

        function toggle(id) {
            for (let i = 0; i < strip.count; i++) {
                const item = strip.itemAt(i)
                if (item && item.toggleId === id)
                    return item
            }
            return null
        }

        function tiles() {
            const out = []
            for (let i = 0; i < strip.count; i++)
                out.push(strip.itemAt(i))
            return out
        }

        function rowTops() {
            const tops = []
            for (const t of tiles()) {
                if (tops.indexOf(t.y) < 0)
                    tops.push(t.y)
            }
            return tops
        }

        function test_named_and_checkable_for_screen_readers_data() {
            return [
                { tag: "speaker", id: "speaker", name: "Phone as speaker", icon: Icons.speaker },
                { tag: "playOnPhone", id: "playOnPhone", name: "Play on phone", icon: Icons.video },
                { tag: "phoneSound", id: "phoneSound", name: "Phone sound on this PC", icon: Icons.music }
            ]
        }

        function test_named_and_checkable_for_screen_readers(data) {
            const t = toggle(data.id)
            verify(t, data.id + " shows")
            compare(t.Accessible.role, Accessible.CheckBox)
            compare(t.Accessible.name, data.name)
            compare(t.Accessible.checked, false)
            compare(t.iconPath, data.icon)
            verify(t.available)
            verify(!t.locked, "no lock: it isn't a phone setting")
            verify(t.activeFocusOnTab)
        }

        function test_same_size_as_the_phones_toggles_on_one_grid() {
            const all = tiles()
            for (const t of all) {
                compare(t.width, all[0].width, "the same width")
                compare(t.height, all[0].height, "the same height")
                verify(t.height >= 52)
            }
            // 5 at 268 px: 4 fit a row, so 3 and 2.
            compare(strip.columns, 3)
            compare(rowTops().length, 2)
            compare(toggle("playOnPhone").x, toggle("dnd").x, "the second row starts on the grid")
            compare(toggle("phoneSound").x, toggle("wifi").x)
            compare(toggle("playOnPhone").y - toggle("dnd").y, all[0].height + strip.spacing, "an even gap between rows")
        }

        function test_one_row_when_there_is_room() {
            strip.width = 560
            waitForRendering(strip, 500)
            compare(rowTops().length, 1)
            const all = tiles()
            const last = all[all.length - 1]
            verify(Math.abs(last.x + last.width - strip.width) < 1, "the row fills the card")
        }

        function test_speaker_turns_on_and_off() {
            const t = toggle("speaker")
            mouseClick(t)
            compare(Preferences.streamPcAudioToPhone, true)
            tryCompare(t, "active", true)
            compare(t.Accessible.checked, true)
            compare(t.Accessible.description, "Streaming PC audio")
            mouseClick(t)
            compare(Preferences.streamPcAudioToPhone, false)
            tryCompare(t, "active", false)
            compare(t.Accessible.description, "")
        }

        function test_play_on_phone_waits_for_a_video() {
            MediaList.canPlayOnPhone = false
            const t = toggle("playOnPhone")
            tryCompare(t, "available", false)
            compare(t.reason, "Play a video on this PC first")
            compare(t.tip, "Play a video on this PC first")
            compare(t.Accessible.description, "Play a video on this PC first")
            verify(!t.locked, "dimmed, without a lock")
            verify(!t.activeFocusOnTab, "off the Tab order, as the greyed-out switch was")
            mouseClick(t)
            t.forceActiveFocus()
            keyClick(Qt.Key_Space)
            keyClick(Qt.Key_Return)
            compare(MediaList.lastPlayOnPhone, null, "nothing asked")
            compare(root.lockedClicks, 0)

            MediaList.canPlayOnPhone = true
            tryCompare(t, "available", true)
            compare(t.Accessible.description, "")
            mouseClick(t)
            compare(MediaList.lastPlayOnPhone, true)
        }

        function test_play_on_phone_can_always_be_turned_off() {
            MediaList.canPlayOnPhone = false
            MediaList.playOnPhoneState = "watching"
            const t = toggle("playOnPhone")
            tryCompare(t, "active", true)
            verify(t.available, "on, it can be turned off")
            compare(t.reason, "")
            compare(t.Accessible.description, "Watching on Pixel")
            compare(handoff.prompt, "")
            mouseClick(t)
            compare(MediaList.lastPlayOnPhone, false)
        }

        function test_play_on_phone_asking_keeps_its_prompt_in_sight() {
            MediaList.playOnPhoneState = "asking"
            const t = toggle("playOnPhone")
            tryCompare(t, "active", true)
            compare(t.Accessible.description, "Tap the notification on Pixel")
            compare(handoff.prompt, "Tap the notification on Pixel")
        }

        function test_phone_sound_from_the_keyboard() {
            const t = toggle("phoneSound")
            t.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Space)
            compare(MediaList.lastPhoneSound.device, "pixel")
            compare(MediaList.lastPhoneSound.on, true)

            MediaList.phoneSoundStates = ({ pixel: "playing" })
            MediaList.revision++
            tryCompare(t, "active", true)
            compare(toggle("phoneSound"), t, "the toggles aren't made again")
            verify(t.activeFocus, "so the focus stays")
            compare(t.Accessible.checked, true)
            compare(t.Accessible.description, "Playing Pixel's sound")
            keyClick(Qt.Key_Enter)
            compare(MediaList.lastPhoneSound.on, false)

            MediaList.phoneSoundStates = ({ pixel: "asking" })
            MediaList.revision++
            tryCompare(t, "detail", "Allow it on Pixel")
            compare(handoff.prompt, "Allow it on Pixel")
        }

        function test_phone_sound_shows_only_when_the_phone_can_send_it() {
            handoff.soundFeatureState = "unavailable"
            tryCompare(strip, "count", 4)
            compare(toggle("phoneSound"), null)

            // Still playing: it stays so it can be turned off.
            MediaList.phoneSoundStates = ({ pixel: "playing" })
            MediaList.revision++
            tryCompare(strip, "count", 5)
            handoff.online = false
            compare(strip.count, 5)
            MediaList.phoneSoundStates = ({})
            MediaList.revision++
            tryCompare(strip, "count", 4)
        }

        function test_tab_walks_the_grid_in_order_and_skips_dimmed() {
            MediaList.canPlayOnPhone = false
            tryCompare(toggle("playOnPhone"), "available", false)
            toggle("wifi").forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Tab)
            verify(toggle("speaker").activeFocus)
            keyClick(Qt.Key_Tab)
            verify(toggle("phoneSound").activeFocus, "Play on phone is skipped while dimmed")
            keyClick(Qt.Key_Backtab, Qt.ShiftModifier)
            verify(toggle("speaker").activeFocus)
        }

        // Nightly 5: every toggle needed two clicks, and lit up the wrong
        // way between them. One click asks the phone once, for the change.
        function test_one_click_asks_once_for_the_change() {
            const t = toggle("dnd")
            mouseClick(t)
            compare(root.dndAsked, [true], "one click asks to turn it on")
            verify(t.shownActive, "and shows it on at once")
            compare(t.Accessible.checked, true)
            // The phone's status from before it took the change: ignored.
            root.dndOn = false
            verify(t.shownActive, "an older state doesn't flip it back")
            root.dndOn = true
            tryCompare(t, "pending", false)
            tryCompare(t, "_holding", false, 3000)
            verify(t.shownActive)

            mouseClick(t)
            compare(root.dndAsked, [true, false], "the next click asks to turn it off")
            verify(!t.shownActive)
            root.dndOn = false
            tryCompare(t, "_holding", false, 3000)
            verify(!t.shownActive)
            compare(t.failure, "", "no \"Couldn't change this\"")
        }

        function test_keyboard_and_screen_reader_ask_once_too() {
            const t = toggle("dnd")
            t.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Space)
            compare(root.dndAsked, [true])
            root.dndOn = true
            tryCompare(t, "_holding", false, 3000)
            t.Accessible.pressAction()
            compare(root.dndAsked, [true, false])
        }

        // A PC toggle flips once per click too, and stays as its source says.
        function test_speaker_one_click_each_way() {
            const t = toggle("speaker")
            mouseClick(t)
            compare(Preferences.streamPcAudioToPhone, true)
            verify(t.shownActive)
            tryCompare(t, "_holding", false, 3000)
            verify(t.shownActive, "still on once the hold ends")
            mouseClick(t)
            compare(Preferences.streamPcAudioToPhone, false)
            verify(!t.shownActive)
            tryCompare(t, "_holding", false, 3000)
            verify(!t.shownActive)
        }

        // The on colour is the look's: the accent, or Graphite's ink.
        function test_on_colour_matches_the_look_data() {
            return [
                { tag: "bloom", theme: "bloom" },
                { tag: "graphite", theme: "graphite" },
                { tag: "hive", theme: "hive" },
                { tag: "glass", theme: "glass" },
                { tag: "fluent", theme: "fluent" }
            ]
        }

        function test_on_colour_matches_the_look(data) {
            Preferences.theme = data.theme
            const t = toggle("dnd")
            const onFill = Theme.graphite ? Theme.surfaceContent : Theme.primary
            const onContent = Theme.graphite ? Theme.surface : Theme.primaryContent
            verify(!Qt.colorEqual(t.fillColor, onFill), "off isn't lit")
            mouseClick(t)
            compare(root.dndAsked, [true])
            verify(Qt.colorEqual(t.fillColor, onFill), "lit in the look's on colour: " + t.fillColor + " vs " + onFill)
            verify(Qt.colorEqual(t.contentColor, onContent))
            root.dndOn = true
            tryCompare(t, "_holding", false, 3000)
            verify(Qt.colorEqual(t.fillColor, onFill), "and stays lit once the phone answers")
            tryVerify(() => Qt.colorEqual(t._fill, onFill), 1000, "the fade lands on it")
        }

        // The phone's own toggles keep their lock.
        function test_a_locked_phone_toggle_still_asks_for_its_lock() {
            root.dndFeature = ({ state: "locked" })
            const t = toggle("dnd")
            tryCompare(t, "locked", true)
            verify(!t.available)
            compare(t.Accessible.description, "")
            mouseClick(t)
            compare(root.lockedClicks, 1)
            compare(root.dndClicks, 0)
            root.dndFeature = ({ state: "available" })
            tryCompare(t, "available", true)
            mouseClick(t)
            compare(root.dndClicks, 1)
        }
    }
}
