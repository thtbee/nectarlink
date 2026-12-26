// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A chat note sits on the right when this PC wrote it and on the left when
// the device did; only this PC's can be changed, and either can be deleted.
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

    SignalSpy { id: copySpy; target: note; signalName: "copyRequested" }
    SignalSpy { id: editSpy; target: note; signalName: "editRequested" }
    SignalSpy { id: deleteSpy; target: note; signalName: "deleteRequested" }
    SignalSpy { id: menuSpy; target: note; signalName: "menuRequested" }

    TestCase {
        name: "ChatNote"
        when: windowShown

        function init() {
            note.mine = true
            note.canEdit = true
            note.dayLabel = ""
            // As it is before anyone touches it.
            note.tapped = false
            root.forceActiveFocus()
            copySpy.clear()
            editSpy.clear()
            deleteSpy.clear()
            menuSpy.clear()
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
