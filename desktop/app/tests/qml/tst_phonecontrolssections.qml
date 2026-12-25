// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Home's Phone controls at each size (#1093): this PC's four toggles (Phone
// as speaker, Play on phone, Phone sound on this PC, Phone as microphone) show at every
// size, Small included, beside the phone's own. Sound and display opens and
// closes at any size and never changes the card's saved size, so closing it
// puts the card back as it was; only a new size changes what it shows.
//
// The stub's catalog has no Phone controls card, so its Chat card stands in
// for one: it has the same three sizes.
Item {
    id: root
    width: 640
    height: 400

    property var chosen: ["dnd", "wifi", "speaker", "playOnPhone", "phoneSound"]
    property bool phoneConnected: true

    HomeLayoutController {
        id: ctl
        deviceId: "phone1"
        deviceName: "Pixel 9"
    }

    MediaHandoffToggles {
        id: handoff
        deviceId: "phone1"
        deviceName: "Pixel 9"
        online: true
        soundFeatureState: "available"
    }

    HomeCardFrame {
        id: card
        cardId: "chat"
        controller: ctl
        width: 400

        PhoneControlsSections {
            id: sections
            size: card.size
            connected: root.phoneConnected
        }
        headerActions: [
            Button {
                id: soundButton
                objectName: "soundButton"
                anchors.verticalCenter: parent.verticalCenter
                variant: "text"
                size: "sm"
                text: sections.soundOpen ? "Less" : "Sound and display"
                onClicked: sections.toggleSound()
            }
        ]
    }

    TestCase {
        name: "PhoneControlsSections"
        when: windowShown

        function shown() {
            return sections.toggles(root.chosen, handoff, t => ["dnd", "wifi"].indexOf(t) >= 0)
        }

        function init() {
            Preferences.resetHomeStub()
            MediaList.phoneSoundStates = ({})
            MediaList.playOnPhoneState = "off"
            MediaList.revision++
            handoff.online = true
            handoff.soundFeatureState = "available"
            root.phoneConnected = true
            root.chosen = ["dnd", "wifi", "speaker", "playOnPhone", "phoneSound"]
            tryCompare(card, "size", "m")
            sections.soundOpen = false
            waitForRendering(card, 500)
        }

        function setSize(size) {
            ctl.setSize("chat", size)
            tryCompare(card, "size", size)
        }

        function test_this_pcs_toggles_show_at_every_size_data() {
            return [{ tag: "s", size: "s" }, { tag: "m", size: "m" }, { tag: "l", size: "l" }]
        }

        function test_this_pcs_toggles_show_at_every_size(data) {
            if (data.size !== "m")
                setSize(data.size)
            compare(shown(), ["dnd", "wifi", "speaker", "playOnPhone", "phoneSound"],
                    "the phone's toggles and this PC's, in the order chosen")
        }

        function test_the_microphone_shows_at_every_size_data() {
            return [{ tag: "s", size: "s" }, { tag: "m", size: "m" }, { tag: "l", size: "l" }]
        }

        // Dimmed when the phone can't, never gone: it says why.
        function test_the_microphone_shows_at_every_size(data) {
            if (data.size !== "m")
                setSize(data.size)
            root.chosen = ["phoneMic", "wifi"]
            compare(shown(), ["phoneMic", "wifi"], "where it was put")
            root.phoneConnected = false
            handoff.online = false
            compare(shown(), ["phoneMic"])
        }

        function test_the_phones_toggles_wait_for_it_and_this_pcs_dont() {
            setSize("s")
            root.phoneConnected = false
            compare(shown(), ["speaker", "playOnPhone", "phoneSound"])
            handoff.online = false
            compare(shown(), ["speaker", "playOnPhone"], "Phone sound shows while the phone can send it")
        }

        function test_sound_and_display_opens_at_small_without_changing_the_size() {
            setSize("s")
            const before = Preferences.homeOps.length
            verify(!sections.soundOpen)
            verify(!sections.soundShown)
            verify(!sections.extrasShown, "Small is the toggles")
            compare(soundButton.text, "Sound and display")

            mouseClick(soundButton)
            verify(sections.soundOpen)
            verify(sections.soundShown)
            verify(sections.extrasShown)
            compare(soundButton.text, "Less")
            compare(card.size, "s", "still Small")
            compare(ctl.sizeOf("chat"), "s")
            compare(Preferences.homeOps.length, before, "nothing saved")

            mouseClick(soundButton)
            verify(!sections.soundOpen, "closes again")
            verify(!sections.extrasShown, "back to the toggles")
            compare(card.size, "s")
            compare(Preferences.homeOps.length, before)
            compare(shown(), ["dnd", "wifi", "speaker", "playOnPhone", "phoneSound"], "the toggles stay as they were")
        }

        function test_large_opens_it_and_less_closes_it_for_now() {
            setSize("l")
            verify(sections.soundOpen, "Large shows Sound and display")
            compare(soundButton.text, "Less")
            const before = Preferences.homeOps.length
            mouseClick(soundButton)
            verify(!sections.soundOpen)
            compare(card.size, "l", "still Large")
            compare(Preferences.homeOps.length, before, "nothing saved")
            mouseClick(soundButton)
            verify(sections.soundOpen)
        }

        function test_a_new_size_shows_what_that_size_shows() {
            sections.toggleSound()
            verify(sections.soundOpen, "opened at Medium")
            setSize("s")
            verify(!sections.soundOpen, "Small closes it")
            setSize("l")
            verify(sections.soundOpen, "Large opens it")
            sections.toggleSound()
            setSize("m")
            verify(!sections.soundOpen)
        }

        function test_nothing_from_the_phone_to_show_while_it_is_away() {
            sections.toggleSound()
            verify(sections.soundOpen)
            root.phoneConnected = false
            verify(!sections.soundShown, "the ringer and sliders need the phone")
        }
    }
}
