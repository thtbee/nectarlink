// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// Typing with an input method in a phone's window (#1249): the word it
// finishes goes to the phone as text, and the keys that spell and pick it
// (pinyin, a candidate's number, Space, Backspace, Enter) stay on the PC.
Item {
    id: root
    width: 200
    height: 200

    MirrorWindow {
        id: mirror
        mirrorKey: "test"
        width: 400
        height: 860

        TestCase {
            name: "MirrorWindowInputMethod"
            when: windowShown

            function find(item, pred) {
                if (!item)
                    return null
                if (pred(item))
                    return item
                const kids = item.children || []
                for (let i = 0; i < kids.length; ++i) {
                    const found = find(kids[i], pred)
                    if (found)
                        return found
                }
                return null
            }
            function video() {
                return find(mirror.contentItem, (i) => i.stream === "test" && i.frosted === false)
            }
            function bubble() {
                return find(mirror.contentItem, (i) => i.objectName === "mirrorPreedit")
            }

            function init() {
                mirror.requestActivate()
                tryVerify(() => mirror.active)
                video().preedit = ""
                video().lastFlush = 0
                video().forceActiveFocus()
                tryVerify(() => video().activeFocus)
                Mirror.texts = []
                Mirror.presses = []
            }
            function cleanup() {
                video().preedit = ""
                Mirror.texts = []
                Mirror.presses = []
            }

            function test_the_picture_takes_input_method_text_under_control() {
                verify(video().acceptsText)
                const windows = Mirror.windows
                const info = JSON.parse(windows)[0]
                try {
                    info.canControl = false
                    Mirror.windows = JSON.stringify([info])
                    verify(!video().acceptsText, "nothing to type into without control")
                } finally {
                    Mirror.windows = windows
                }
                verify(video().acceptsText)
            }

            function test_keys_stay_on_the_pc_while_a_word_is_composed() {
                video().preedit = "nihao"
                tryVerify(() => bubble().visible, 1000, "the word being spelled shows")
                compare(find(bubble(), (i) => i.text === "nihao") !== null, true)
                keyClick(Qt.Key_N)
                keyClick(Qt.Key_1)
                keyClick(Qt.Key_Space)
                keyClick(Qt.Key_Backspace)
                keyClick(Qt.Key_Left)
                keyClick(Qt.Key_Return)
                keyClick(Qt.Key_Escape)
                compare(Mirror.texts, [], "no letters or numbers reach the phone")
                compare(Mirror.presses, [], "no Backspace, Enter or Back either")
            }

            function test_the_finished_word_goes_as_text() {
                video().preedit = "nihao"
                video().preedit = ""
                video().textCommitted("你好")
                compare(Mirror.texts, ["你好"])
                verify(!bubble().visible, "nothing left composing")
                // Typing goes on as before.
                keyClick(Qt.Key_A)
                keyClick(Qt.Key_1)
                keyClick(Qt.Key_Backspace)
                compare(Mirror.texts, ["你好", "a", "1"])
                compare(Mirror.presses, ["backspace"])
            }

            function test_letters_rewritten_together_go_as_one_text() {
                keyClick(Qt.Key_Backspace)
                video().typeText("\u01b0")
                video().typeText("\u01a1")
                video().typeText("n")
                compare(Mirror.texts, [], "held for a moment")
                tryCompare(Mirror, "texts", ["\u01b0\u01a1n"])
                video().typeText("\u1ee3")
                keyClick(Qt.Key_Backspace)
                compare(Mirror.texts, ["\u01b0\u01a1n", "\u1ee3"], "sent before the next Backspace")
            }

            function test_a_click_sends_the_held_text_first() {
                video().typeText("\u01b0")
                compare(Mirror.texts, [], "held for a moment")
                mouseClick(video(), video().width / 2, video().height / 2)
                compare(Mirror.texts, ["\u01b0"], "sent before the click")
            }

            function test_the_windows_own_shortcuts_still_work_while_composing() {
                video().preedit = "ni"
                const hidden = Preferences.hideMirrorToolbar
                try {
                    keyClick(Qt.Key_T, Qt.ControlModifier | Qt.ShiftModifier)
                    compare(Preferences.hideMirrorToolbar, !hidden, "Ctrl+Shift+T hides the toolbar")
                } finally {
                    mirror.setToolbarHidden(hidden)
                }
                compare(Mirror.texts, [])
                compare(Mirror.presses, [])
            }
        }
    }
}
