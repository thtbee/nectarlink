// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A chat note sits on the right when this PC wrote it and on the left when
// the device did; only this PC's can be changed, and either can be deleted. A
// clock says that one still waits, and part of its text can be copied.
Item {
    id: root
    width: 600
    height: 300

    ChatNote {
        id: note
        width: root.width
        text: "Milk, eggs, bread"
        mine: true
        canEdit: true
        timestamp: 1700000000
    }

    // Where a copied text is pasted.
    TextEdit { id: pasted; y: 200; width: 200; height: 40 }

    SignalSpy { id: copySpy; target: note; signalName: "copyRequested" }
    SignalSpy { id: editSpy; target: note; signalName: "editRequested" }
    SignalSpy { id: deleteSpy; target: note; signalName: "deleteRequested" }
    SignalSpy { id: menuSpy; target: note; signalName: "menuRequested" }
    SignalSpy { id: retrySpy; target: note; signalName: "retryRequested" }

    TestCase {
        name: "ChatNote"
        when: windowShown

        function init() {
            note.mine = true
            note.canEdit = true
            note.dayLabel = ""
            note.noteState = ""
            note.online = false
            note.text = "Milk, eggs, bread"
            // As it is before anyone touches it.
            note.tapped = false
            root.forceActiveFocus()
            copySpy.clear()
            editSpy.clear()
            deleteSpy.clear()
            menuSpy.clear()
            retrySpy.clear()
        }

        function test_a_waiting_note_has_a_clock_until_its_sent() {
            const mark = findChild(note, "stateMark")
            const plain = note.height
            tryCompare(mark, "opacity", 0, 1000)
            note.noteState = "waiting"
            tryCompare(mark, "opacity", 1, 1000)
            compare(note.height, plain, "nothing moves")
            compare(note.stateText.length > 0, true, "said in words too")
            verify(!findChild(note, "retryButton").visible)
            note.noteState = ""
            tryCompare(mark, "opacity", 0, 1000)
        }

        // Connected, it's gone in a moment: a clock would only flash.
        function test_a_note_on_its_way_shows_the_clock_only_when_it_takes_long() {
            note.online = true
            note.noteState = "waiting"
            wait(300)
            compare(note.showWaiting, false)
            tryCompare(note, "showWaiting", true, 4000)
        }

        function test_a_note_that_couldnt_be_sent_says_so_and_offers_to_try_again() {
            note.noteState = "failed"
            const time = findChild(note, "time")
            verify(time.text.length > note.timeText.length, "in words, beside the time")
            const retry = findChild(note, "retryButton")
            verify(retry.visible)
            retry.clicked()
            compare(retrySpy.count, 1)
        }

        function test_part_of_a_note_is_selected_with_the_mouse_and_copied() {
            const text = findChild(note, "noteText")
            const from = text.positionToRectangle(6)
            const to = text.positionToRectangle(10)
            const y = from.y + from.height / 2
            mousePress(text, from.x, y)
            mouseMove(text, (from.x + to.x) / 2, y)
            mouseMove(text, to.x, y)
            mouseRelease(text, to.x, y)
            compare(text.selectedText, "eggs")
            verify(text.activeFocus, "Ctrl+C is the note's")
            pasted.text = ""
            keyClick(Qt.Key_C, Qt.ControlModifier)
            pasted.forceActiveFocus()
            pasted.paste()
            compare(pasted.text, "eggs")
        }

        function test_this_pcs_notes_are_on_the_right_and_the_devices_on_the_left() {
            const bubble = findChild(note, "bubble")
            verify(bubble.x + bubble.width > note.width / 2)
            verify(bubble.x > note.width - bubble.width - 40, "against the right edge")
            note.mine = false
            note.canEdit = false
            tryVerify(() => bubble.x < 40, 1000, "against the left edge")
        }

        function test_only_a_note_that_can_be_changed_offers_edit() {
            verify(findChild(note, "editButton").visible)
            note.canEdit = false
            verify(!findChild(note, "editButton").visible)
            verify(findChild(note, "copyButton").visible)
            verify(findChild(note, "deleteButton").visible)
        }

        function test_its_buttons_ask_for_what_they_say() {
            findChild(note, "copyButton").clicked()
            findChild(note, "editButton").clicked()
            findChild(note, "deleteButton").clicked()
            compare(copySpy.count, 1)
            compare(editSpy.count, 1)
            compare(deleteSpy.count, 1)
        }

        function test_the_buttons_show_when_one_of_them_has_focus() {
            const actions = findChild(note, "actions")
            tryCompare(actions, "opacity", 0, 1000)
            findChild(note, "deleteButton").forceActiveFocus()
            tryCompare(actions, "opacity", 1, 1000)
        }

        // A finger can't hover, so the first tap only shows them.
        function test_a_tap_shows_the_buttons_before_it_presses_one() {
            root.forceActiveFocus()
            mouseMove(root, 1, root.height - 1)
            const actions = findChild(note, "actions")
            const button = findChild(note, "deleteButton")
            tryCompare(actions, "opacity", 0, 1000)
            touchEvent(button).press(0, button).commit().release(0, button).commit()
            compare(deleteSpy.count, 0)
            tryCompare(actions, "opacity", 1, 1000)
            touchEvent(button).press(0, button).commit().release(0, button).commit()
            compare(deleteSpy.count, 1)
        }

        function test_a_day_label_adds_room_above_the_note() {
            const plain = note.height
            note.dayLabel = "Today"
            verify(note.height > plain)
        }

        function test_web_links_become_links_and_stop_at_punctuation() {
            compare(Format.linkified("see https://example.com/a?b=1&c=2."),
                    'see <a href="https://example.com/a?b=1&amp;c=2">https://example.com/a?b=1&amp;c=2</a>.')
            compare(Format.linkified("no link here"), "no link here")
        }

        function test_a_text_cant_add_attributes_to_its_link() {
            const html = Format.linkified('https://a"href="file:///C:/Windows/System32/calc.exe"x')
            compare(html, '<a href="https://a">https://a</a>&quot;href=&quot;file:///C:/Windows/System32/calc.exe&quot;x')
            verify(Format.linkified("https://a'onclick='x").indexOf("onclick='") < 0)
        }

        function test_right_click_asks_for_the_context_menu() {
            const bubble = findChild(note, "bubble")
            mouseClick(bubble, bubble.width / 2, bubble.height / 2, Qt.RightButton)
            compare(menuSpy.count, 1)
        }
    }
}
