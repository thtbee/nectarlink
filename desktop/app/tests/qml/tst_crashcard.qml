// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// The crash card: shows for a crash, sends it, opens Report a problem to
// look first, and goes away for good with "Don't ask about crashes".
Item {
    id: root
    width: 800
    height: 600

    CrashCard { id: card; eligible: true }

    TestCase {
        name: "CrashCard"
        when: windowShown

        function init() {
            Report.crash = "b3af6c6e31db"
            Report.crashState = ""
            Report.crashSends = 0
        }

        // The visible item with this text.
        function named(item, text) {
            if (item.visible && item.text === text)
                return item
            const kids = item.children
            for (let i = 0; i < kids.length; i++) {
                const found = named(kids[i], text)
                if (found)
                    return found
            }
            return null
        }

        function press(text) {
            const item = named(card, text)
            verify(item !== null, text)
            waitForPolish(item.Window.window)
            mouseClick(item)
        }

        function test_shows_for_a_crash_only() {
            tryVerify(() => card.visible)
            Report.crash = ""
            tryVerify(() => !card.visible)
        }

        function test_send() {
            press("Send")
            compare(Report.crashSends, 1)
            verify(card.sent)
        }

        function test_look_first_opens_report_a_problem() {
            let opened = 0
            const listener = () => opened++
            Report.requested.connect(listener)
            press("Look first")
            Report.requested.disconnect(listener)
            compare(opened, 1)
            tryVerify(() => !card.visible)
        }

        function test_not_now_sends_nothing() {
            press("Not now")
            compare(Report.crashSends, 0)
            verify(!card.visible)
        }

        function test_off() {
            press("Don't ask about crashes")
            tryVerify(() => !card.visible)
        }
    }
}
