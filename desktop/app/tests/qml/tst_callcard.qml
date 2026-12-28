// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The call on Home and Calls. While the phone rings it says so, with Answer,
// Silence and Decline; once answered it's one row with the call's controls,
// Hold and the volume in a menu.
Item {
    id: root
    width: 1000
    height: 600

    CallCard {
        id: card
        width: 900
    }

    TestCase {
        name: "CallCard"
        when: windowShown

        function init() {
            card.width = 900
            PhoneCall.active = true
            PhoneCall.ringing = false
            PhoneCall.silenced = false
            PhoneCall.held = false
            PhoneCall.canHold = false
            PhoneCall.canEnd = true
            PhoneCall.controls = true
            PhoneCall.app = ""
            PhoneCall.caller = "Sam Rivera"
            PhoneCall.number = "+1 555 0100"
            PhoneCall.since = 0
            PhoneCall.volumeSteps = []
            PhoneCall.answers = 0
            PhoneCall.ends = 0
            PhoneCall.silences = 0
        }
        function cleanup() {
            card.menu.close()
            PhoneCall.active = false
            PhoneCall.ringing = false
            PhoneCall.canEnd = false
            PhoneCall.controls = false
            PhoneCall.canHold = false
            PhoneCall.held = false
        }
        function part(name) {
            const found = findChild(card, name)
            verify(found, name + " is there")
            return found
        }

        function test_a_ringing_call_can_be_answered_silenced_and_declined() {
            PhoneCall.ringing = true
            PhoneCall.controls = false
            compare(part("callHeading").text, "Incoming call")
            verify(part("callRinging").visible)
            verify(!part("callControls").visible, "no call controls yet")
            verify(!part("callElevatedNote").visible)
            waitForRendering(card, 1000)
            for (const name of ["callAnswer", "callSilence", "callDecline"]) {
                verify(part(name).visible, name)
                compare(part(name).height, 48)
            }
            mouseClick(part("callAnswer"))
            compare(PhoneCall.answers, 1)
            mouseClick(part("callSilence"))
            compare(PhoneCall.silences, 1)
            mouseClick(part("callDecline"))
            compare(PhoneCall.ends, 1)
        }

        function test_a_silenced_call_and_one_the_pc_cant_answer() {
            PhoneCall.ringing = true
            PhoneCall.silenced = true
            verify(!part("callSilence").visible)
            verify(part("callAnswer").visible)
            PhoneCall.silenced = false
            PhoneCall.canEnd = false
            verify(!part("callAnswer").visible && !part("callDecline").visible)
            verify(part("callSilence").visible)
        }

        function test_an_answered_call_is_one_row() {
            compare(part("callHeading").text, "On a call")
            verify(!part("callRinging").visible)
            verify(part("callControls").visible)
            compare(card.implicitHeight, 72 + card.padding * 2)
            waitForPolish(card.Window.window)
            mouseClick(part("callEnd"))
            compare(PhoneCall.ends, 1)
            PhoneCall.held = true
            compare(part("callHeading").text, "On hold")
        }

        function test_a_narrow_card_puts_them_under_the_name_and_keeps_them_inside() {
            card.width = 380
            PhoneCall.callAudioAvailable = true
            waitForRendering(card, 1000)
            const row = part("callControls")
            verify(row.y > 40, "under the name")
            verify(row.x >= 0 && row.width <= card.width - card.padding * 2, "inside the card")
            PhoneCall.ringing = true
            const ring = part("callRinging")
            verify(ring.width <= card.width - card.padding * 2 + 0.5, "so do Answer and Decline")
            PhoneCall.callAudioAvailable = false
        }

        function test_a_phone_that_keeps_the_sound_says_why() {
            verify(!part("callAudioKeptNote").visible)
            PhoneCall.callAudioKept = true
            verify(part("callAudioKeptNote").visible)
            PhoneCall.ringing = true
            verify(!part("callAudioKeptNote").visible, "not while it rings")
            PhoneCall.callAudioKept = false
        }

        function test_a_missing_headset_says_so_and_plays_here_only_when_asked() {
            const note = part("callAudioWaiting")
            verify(!note.visible)
            PhoneCall.callAudioWaiting = true
            verify(note.visible)
            waitForPolish(card.Window.window)
            PhoneCall.playsHere = 0
            mouseClick(part("callPlayHere"))
            compare(PhoneCall.playsHere, 1)
            PhoneCall.ringing = true
            verify(!note.visible, "not while it rings")
            PhoneCall.callAudioWaiting = false
        }

        function test_the_menu_holds_and_steps_the_volume() {
            PhoneCall.canHold = true
            compare(card.moreEntries.map(e => e.key).join(), "hold,volumeUp,volumeDown")
            const menu = card.menu
            card.openMore(false)
            menu.chosen("volumeUp")
            menu.chosen("volumeDown")
            compare(PhoneCall.volumeSteps.join(), "true,false")
            tryVerify(() => menu.opened, 1000, "it stays for the next step")
            menu.close()
            wait(0)
            menu.chosen("hold")
            verify(PhoneCall.held)
        }
    }
}
