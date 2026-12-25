// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Button's presses: a held key counts once, and one that asks something
// takes no answer until it has been on screen for a moment.
Item {
    id: root
    width: 400
    height: 300

    Component {
        id: plain
        Button { text: "Send" }
    }
    Component {
        id: asking
        Button { text: "Allow"; armAfterMs: 250 }
    }
    Component {
        id: iconic
        IconButton { iconPath: Icons.volumeUp; label: "Louder" }
    }
    SignalSpy { id: clicks; signalName: "clicked" }

    TestCase {
        name: "Button"
        when: windowShown

        function init() { clicks.target = null }

        function make(component) {
            const b = createTemporaryObject(component, root)
            verify(b !== null)
            clicks.target = b
            clicks.clear()
            return b
        }
        // QtTest can't send a key's repeats, so the handler gets them directly.
        function key(repeat) {
            return { key: Qt.Key_Return, isAutoRepeat: repeat, accepted: false }
        }

        function test_a_held_key_presses_once() {
            const b = make(plain)
            b.pressKey(key(false))
            const held = key(true)
            b.pressKey(held)
            compare(clicks.count, 1)
            verify(held.accepted, "the repeat doesn't go on to what the button sits in")
        }

        function test_real_keys_still_press() {
            const b = make(plain)
            b.forceActiveFocus()
            keyClick(Qt.Key_Return)
            keyClick(Qt.Key_Space)
            compare(clicks.count, 2)
        }

        function test_icon_buttons_repeat_only_where_asked() {
            const b = make(iconic)
            b.pressKey(key(false))
            b.pressKey(key(true))
            compare(clicks.count, 1)
            b.keyRepeats = true
            b.pressKey(key(true))
            compare(clicks.count, 2)
        }

        function test_takes_no_press_until_armed() {
            const b = make(asking)
            verify(b.arming)
            mouseClick(b)
            b.pressKey(key(false))
            compare(clicks.count, 0)
            tryVerify(() => !b.arming)
            mouseClick(b)
            compare(clicks.count, 1)
        }

        function test_waits_again_when_shown_enabled_or_asked() {
            const b = make(asking)
            tryVerify(() => !b.arming)
            b.visible = false
            b.visible = true
            verify(b.arming, "shown again")
            tryVerify(() => !b.arming)
            b.enabled = false
            verify(!b.arming)
            b.enabled = true
            verify(b.arming, "enabled again")
            tryVerify(() => !b.arming)
            b.arm()
            verify(b.arming, "something new is asked")
        }

        // The button that turns into its own question: a double click is one answer short.
        function test_a_double_click_does_not_answer_the_question() {
            const b = make(plain)
            let asked = false
            b.clicked.connect(() => { if (!asked) { asked = true; b.armAfterMs = 300 } })
            mouseClick(b)
            mouseClick(b)
            compare(clicks.count, 1)
            tryVerify(() => !b.arming)
            mouseClick(b)
            compare(clicks.count, 2)
        }
    }
}
