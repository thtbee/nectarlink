// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Home's Phone controls: this PC's four toggles (Phone as speaker, Play on
// phone, Phone sound on this PC, Phone as microphone) sit beside the phone's own as the same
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
            micIs("off", "pixel")
            PhoneMic.asked = []
            PhoneMic.cableMissing = false
            handoff.micFeature = ({ state: "available" })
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
            micIs("off", "")
            PhoneMic.asked = []
            MediaList.playOnPhoneState = "off"
            MediaList.canPlayOnPhone = false
            MediaList.playOnPhoneName = ""
            MediaList.phoneSoundStates = ({})
            MediaList.revision++
        }

        // Where the phone's microphone is, and whose.
        function micIs(phase, device) {
            PhoneMic.device = device
            PhoneMic.phase = phase
        }

        // The microphone's toggle, beside the others.
        function mic() {
            root.chosen = ["dnd", "wifi", "speaker", "playOnPhone", "phoneSound", "phoneMic"]
            tryCompare(strip, "count", 6)
            waitForRendering(strip, 500)
            return toggle("phoneMic")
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

        // The last toggle stands at the window's edge, and its tip is wider than it.
        function test_the_tip_stays_inside_the_window() {
            const host = root.Window.contentItem
            const at = strip.x
            try {
                for (const x of [host.width - strip.width - 4, -4]) {
                    strip.x = x
                    waitForRendering(strip, 500)
                    for (const t of [toggle("dnd"), toggle("speaker")]) {
                        t.reject("Connect the phone to use its microphone.")
                        const tip = findChild(t, "toggleTip")
                        tryVerify(() => tip.visible)
                        verify(tip.width > t.width)
                        const left = tip.mapToItem(host, 0, 0).x
                        verify(left >= 0, "left " + left)
                        verify(left + tip.width <= host.width, "right " + (left + tip.width) + " of " + host.width)
                        t.reject("")
                    }
                }
            } finally {
                strip.x = at
            }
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

        function test_mic_looks_like_its_neighbours() {
            const t = mic()
            compare(t.Accessible.role, Accessible.CheckBox)
            compare(t.Accessible.name, "Phone as microphone")
            compare(t.Accessible.checked, false)
            compare(t.shortTitle, "Mic")
            compare(t.iconPath, Icons.mic)
            verify(t.available && !t.locked && t.activeFocusOnTab)
            const beside = toggle("phoneSound")
            compare(t.width, beside.width)
            compare(t.height, beside.height)
            compare(t.y, beside.y, "in the same row")
        }

        function test_mic_starts_asks_goes_live_and_stops() {
            const t = mic()
            mouseClick(t)
            compare(PhoneMic.asked, ["start pixel"], "this phone's, once")
            verify(t.shownActive, "lit at once")

            micIs("asking", "pixel")
            tryCompare(t, "active", true)
            compare(handoff.prompt, "Tap Start on Pixel.")
            compare(t.Accessible.description, "Tap Start on Pixel.")
            compare(toggle("phoneMic"), t, "the toggles aren't made again")

            micIs("live", "pixel")
            compare(handoff.prompt, "", "nothing left to tap")
            compare(t.Accessible.checked, true)
            compare(t.Accessible.description, "Using Pixel's microphone")

            tryCompare(t, "_holding", false, 3000)
            mouseClick(t)
            compare(PhoneMic.asked, ["start pixel", "stop"])
            micIs("off", "pixel")
            tryCompare(t, "active", false)
            compare(t.Accessible.description, "")
        }

        // The phone's own tile, or Settings, started it.
        function test_mic_follows_a_start_and_stop_made_elsewhere() {
            const t = mic()
            verify(!t.shownActive)
            micIs("live", "pixel")
            tryCompare(t, "shownActive", true)
            micIs("off", "pixel")
            tryCompare(t, "shownActive", false)
            compare(PhoneMic.asked, [])
        }

        function test_mic_can_be_stopped_before_the_phone_answers() {
            micIs("asking", "pixel")
            const t = mic()
            t.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Space)
            compare(PhoneMic.asked, ["stop"])
        }

        function test_mic_of_another_phone_isnt_this_ones() {
            micIs("live", "galaxy")
            const t = mic()
            verify(!t.shownActive, "it's the other phone's")
            verify(t.available)
            compare(handoff.prompt, "")
            mouseClick(t)
            compare(PhoneMic.asked, ["start pixel"], "started for this one, which takes its place")
        }

        // VB-CABLE was chosen and is away: nothing hears the phone.
        function test_mic_says_when_no_app_can_hear_it() {
            const why = "VB-CABLE isn't available, so apps can't hear the phone."
            const t = mic()
            PhoneMic.cableMissing = true
            tryCompare(t, "available", false)
            compare(handoff.micReason, why)

            // Started on the phone, or gone since.
            micIs("asking", "pixel")
            compare(handoff.prompt, "Tap Start on Pixel.")
            micIs("live", "pixel")
            tryCompare(t, "available", true)
            compare(handoff.prompt, why)
            compare(t.Accessible.description, why)

            PhoneMic.cableMissing = false
            compare(handoff.prompt, "")
            compare(t.Accessible.description, "Using Pixel's microphone")
            micIs("live", "galaxy")
            PhoneMic.cableMissing = true
            compare(handoff.prompt, "", "another phone's is said on its own Home")
        }

        function test_mic_says_why_it_cant_be_used_data() {
            return [
                { tag: "away", online: false, feature: { state: "available" }, reason: "Connect Pixel to use its microphone." },
                { tag: "old phone app", online: true, feature: { state: "locked", action: "updateApp" }, reason: "Update NectarLink on Pixel to use its microphone." },
                { tag: "not allowed there", online: true, feature: { state: "locked", action: "allowOnPhone", target: "mic" }, reason: "The microphone is turned off for this PC on Pixel." },
                { tag: "off here", online: true, feature: { state: "locked", action: "enableToggle", target: "mic" }, reason: "Phone as microphone is off for Pixel in Settings › Sound and media." },
                { tag: "never", online: true, feature: { state: "unsupported", reason: "harmonyos" }, reason: "Pixel's microphone can't be used on this PC." }
            ]
        }

        function test_mic_says_why_it_cant_be_used(data) {
            mic()
            handoff.online = data.online
            handoff.micFeature = data.feature
            // Taken now: the toggles are made again as Phone sound goes with the phone.
            tryVerify(() => toggle("phoneMic"))
            const t = toggle("phoneMic")
            tryCompare(t, "available", false)
            verify(!t.locked, "dimmed, without a lock")
            compare(t.tip, data.reason)
            compare(t.Accessible.description, data.reason)
            compare(handoff.micReason, data.reason)
            verify(!t.activeFocusOnTab)
            mouseClick(t)
            compare(PhoneMic.asked, [], "nothing asked")

            // Already live, it can still be stopped.
            micIs("live", "pixel")
            tryCompare(t, "available", true)
            compare(handoff.micReason, "")
            mouseClick(t)
            compare(PhoneMic.asked, ["stop"])
        }

        // Right to left and with large text the toggles stay one even grid.
        function test_mic_keeps_the_grid_with_large_text_and_right_to_left_data() {
            return [
                { tag: "large text", textSize: 150, mirrored: false },
                { tag: "right to left", textSize: 100, mirrored: true },
                { tag: "both", textSize: 150, mirrored: true }
            ]
        }

        function test_mic_keeps_the_grid_with_large_text_and_right_to_left(data) {
            Preferences.textSize = data.textSize
            strip.LayoutMirroring.enabled = data.mirrored
            strip.LayoutMirroring.childrenInherit = true
            const t = mic()
            const size = [t.width, t.height]
            for (const other of tiles()) {
                compare([other.width, other.height], size, "the same size")
                verify(other.x >= -0.5 && other.x + other.width <= strip.width + 0.5, "inside the card")
            }
            strip.LayoutMirroring.enabled = false
            Preferences.textSize = 100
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
