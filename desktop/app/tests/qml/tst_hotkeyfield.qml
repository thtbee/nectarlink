// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The box that records a global shortcut: what it takes, what it leaves to
// the apps, and what it says when a shortcut can't work.
Item {
    id: root
    width: 500
    height: 200

    Component {
        id: component
        HotkeyField {
            value: "Ctrl+Alt+S"
            fallback: "Ctrl+Alt+S"
            label: "Shelf shortcut"
            property var saved: []
            onRecorded: (keys) => { saved = saved.concat([keys]); value = keys }
        }
    }

    TestCase {
        name: "HotkeyField"
        when: windowShown

        function init() { Preferences.takenHotkeys = "" }

        function make() {
            const field = createTemporaryObject(component, root)
            verify(field !== null)
            findChild(field, "hotkeyInput").forceActiveFocus()
            return field
        }

        function test_records_the_keys_pressed() {
            const field = make()
            keyClick(Qt.Key_K, Qt.ControlModifier | Qt.AltModifier)
            compare(field.saved, ["Ctrl+Alt+K"])
            compare(findChild(field, "hotkeyInput").text, "Ctrl+Alt+K")
            keyClick(Qt.Key_F9, Qt.ControlModifier)
            compare(field.value, "Ctrl+F9")
            compare(field.problem, "")
        }

        function test_a_mac_has_its_own_signs_for_the_keys() {
            const field = make()
            field.onMac = true
            const input = findChild(field, "hotkeyInput")
            compare(input.text, "⌥⌘S")
            keyClick(Qt.Key_K, Qt.ControlModifier | Qt.AltModifier)
            compare(field.value, "Ctrl+Alt+K", "saved as ever")
            compare(input.text, "⌥⌘K")
            keyClick(Qt.Key_B, Qt.ControlModifier)
            verify(field.problem.indexOf("⌘B") >= 0 && field.problem.indexOf("Ctrl") < 0, field.problem)
            compare(input.text, "⌥⌘K")
            // Copied from the box and put in again.
            keyClick(Qt.Key_A, Qt.ControlModifier)
            keyClick(Qt.Key_X, Qt.ControlModifier)
            compare(field.value, "")
            keyClick(Qt.Key_V, Qt.ControlModifier)
            compare(field.value, "Ctrl+Alt+K")
        }

        // Greek, Cyrillic, Arabic: by the key's place, as the system's shortcuts go.
        function test_a_keyboard_with_other_letters_records_too() {
            if (Qt.platform.os === "osx") skip("not on a Mac")
            const field = make()
            const from = Qt.platform.os === "linux" ? 8 : 0
            const press = (key, place, modifiers) => field.comboOf({ key: key, nativeScanCode: place + from, modifiers: modifiers })
            const both = Qt.ControlModifier | Qt.AltModifier
            compare(press(0x418, 0x30, both), "Ctrl+Alt+B", "Russian")
            compare(press(0x3a9, 0x2f, both), "Ctrl+Alt+V", "Greek")
            compare(press(0x634, 0x1e, both), "Ctrl+Alt+A", "Arabic")
            compare(press(0x6f1, 0x02, both), "Ctrl+Alt+1", "a Persian digit")
            compare(press(0x411, 0x33, both), "Ctrl+Alt+,")
            compare(press(0x418, 0x30, Qt.NoModifier), "")
            // What's Latin goes by its letter: Z on a German keyboard, and what AltGr types on a Polish one.
            compare(press(Qt.Key_Z, 0x15, both), "Ctrl+Alt+Z")
            compare(press(0x104, 0x1e, both), "")
            compare(press(0x418, 0x57, both), "")
        }

        function test_a_shortcut_with_no_keys_says_so() {
            const field = make()
            const none = findChild(field, "hotkeyNone")
            verify(!none.visible)
            keyClick(Qt.Key_Backspace)
            compare(field.value, "")
            verify(none.visible)
            keyClick(Qt.Key_K, Qt.ControlModifier | Qt.AltModifier)
            verify(!none.visible)
        }

        function test_leaves_typing_and_editing_keys_to_the_apps_data() {
            return [
                { tag: "Ctrl+B", key: Qt.Key_B, mods: Qt.ControlModifier },
                { tag: "Ctrl+Space", key: Qt.Key_Space, mods: Qt.ControlModifier },
                { tag: "Shift+H", key: Qt.Key_H, mods: Qt.ShiftModifier },
                { tag: "Shift+/", key: Qt.Key_Question, mods: Qt.ShiftModifier }
            ]
        }
        function test_leaves_typing_and_editing_keys_to_the_apps(data) {
            const field = make()
            keyClick(data.key, data.mods)
            compare(field.saved, [])
            compare(findChild(field, "hotkeyInput").text, "Ctrl+Alt+S")
            verify(field.problem.indexOf(data.tag) >= 0, field.problem)
            // Said until the next keys, and not for a shortcut that's fine.
            keyClick(Qt.Key_J, Qt.ControlModifier | Qt.AltModifier)
            compare(field.problem, "")
        }

        function test_editing_keys_work_on_the_box() {
            const field = make()
            const input = findChild(field, "hotkeyInput")
            keyClick(Qt.Key_A, Qt.ControlModifier)
            compare(input.selectedText, "Ctrl+Alt+S")
            keyClick(Qt.Key_C, Qt.ControlModifier)
            compare(field.saved, [])
            compare(field.problem, "")
            keyClick(Qt.Key_X, Qt.ControlModifier)
            compare(field.saved, [""])
            keyClick(Qt.Key_V, Qt.ControlModifier)
            compare(field.saved, ["", "Ctrl+Alt+S"])
        }

        function test_words_that_are_not_a_shortcut_are_not_saved() {
            const field = make()
            field.take("hello")
            compare(field.saved, [])
            compare(field.problem, field.notOne)
            field.take(" ctrl + shift + f10 ")
            compare(field.saved, ["Ctrl+Shift+F10"])
            keyClick(Qt.Key_H)
            compare(field.saved.length, 1)
            compare(field.problem, field.notOne)
        }

        function test_backspace_turns_it_off_and_reset_brings_it_back() {
            const field = make()
            keyClick(Qt.Key_Backspace)
            compare(field.value, "")
            compare(field.problem, "")
            field.take(field.fallback)
            compare(field.value, "Ctrl+Alt+S")
        }

        function test_says_when_another_app_or_shortcut_has_the_keys() {
            const field = make()
            field.others = [{ name: "Take photo", keys: "ctrl+alt+s" }]
            verify(field.problem.indexOf("Take photo") >= 0)
            field.others = []
            compare(field.problem, "")
            Preferences.takenHotkeys = "Ctrl+Alt+C\nCtrl+Alt+S"
            verify(field.problem.length > 0)
            compare(field.saved, [])
        }

        // The boxes write punctuation keys as the PC's parser reads them
        // (#1281): by the US key without Shift.
        function test_punctuation_keys_are_written_without_shift() {
            const field = make()
            const press = (key, modifiers) => field.comboOf({ key: key, modifiers: modifiers })
            compare(press(Qt.Key_QuoteLeft, Qt.ControlModifier), "Ctrl+`")
            compare(press(Qt.Key_AsciiTilde, Qt.ControlModifier | Qt.ShiftModifier), "Ctrl+Shift+`")
            compare(press(Qt.Key_Slash, Qt.ControlModifier | Qt.AltModifier), "Ctrl+Alt+/")
            compare(press(Qt.Key_Question, Qt.ControlModifier | Qt.ShiftModifier), "Ctrl+Shift+/")
            compare(press(Qt.Key_Plus, Qt.ControlModifier | Qt.ShiftModifier), "Ctrl+Shift+=")
            compare(press(Qt.Key_Bar, Qt.AltModifier | Qt.ShiftModifier), "Alt+Shift+\\")
            compare(press(Qt.Key_BracketLeft, Qt.ControlModifier), "Ctrl+[")
            compare(press(Qt.Key_Semicolon, Qt.ControlModifier), "Ctrl+;")
            compare(press(Qt.Key_Apostrophe, Qt.ControlModifier), "Ctrl+'")
            compare(press(Qt.Key_Comma, Qt.ControlModifier), "Ctrl+,")
            compare(press(Qt.Key_Period, Qt.ControlModifier), "Ctrl+.")
            compare(press(Qt.Key_Minus, Qt.ControlModifier), "Ctrl+-")
            // Letters, a key without a modifier, and keys it can't use.
            compare(press(Qt.Key_S, Qt.ControlModifier | Qt.AltModifier), "Ctrl+Alt+S")
            compare(press(Qt.Key_QuoteLeft, Qt.NoModifier), "")
            compare(press(Qt.Key_At, Qt.ControlModifier), "")
            compare(press(Qt.Key_Odiaeresis, Qt.ControlModifier), "")
            field.take("Ctrl+`")
            compare(field.value, "Ctrl+`", "Ctrl with a punctuation key is fine")
        }
    }
}
