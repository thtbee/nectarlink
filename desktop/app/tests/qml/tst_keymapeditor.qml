// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The key mapping editor (#739): items added, moved, bound and removed,
// from the keyboard as well as the mouse, and what Done saves.
Item {
    id: root
    width: 400
    height: 800

    KeymapEditor {
        id: editor
        anchors.fill: parent
        property var savedJson: []
        property int cancels: 0
        onSaved: (json) => savedJson = savedJson.concat([json])
        onCancelled: cancels += 1
    }

    TestCase {
        name: "KeymapEditor"
        when: windowShown

        readonly property var profile: ({
            name: "Wild Rift",
            orientation: "landscape",
            switchKey: "Backquote",
            switchLabel: "`",
            items: [
                { type: "tap", key: "KeyE", label: "E", x: 0.8, y: 0.6 },
                { type: "joystick", x: 0.2, y: 0.7, r: 0.1,
                  keys: { up: "KeyW", left: "KeyA", down: "KeyS", right: "KeyD" },
                  labels: { up: "W", left: "A", down: "S", right: "D" } }
            ]
        })

        function init() {
            Keymap.reset()
            editor.savedJson = []
            editor.cancels = 0
            editor.begin(profile)
            verify(editor.activeFocus)
        }

        // The physical key the next key press stands for, then the press.
        function press(name, key, text) {
            Keymap.nextKey = name
            keyClick(key, Qt.NoModifier)
        }

        function test_begins_with_the_profile_and_saves_it_back() {
            compare(editor.items.length, 2)
            compare(editor.selected, -1)
            editor.finish()
            compare(editor.savedJson.length, 1)
            const saved = JSON.parse(editor.savedJson[0])
            compare(saved.format, 1)
            compare(saved.name, "Wild Rift")
            compare(saved.orientation, "landscape")
            compare(saved.switch_key, "Backquote")
            // What's saved is the file's shape: no labels.
            compare(saved.items[0], { type: "tap", key: "KeyE", x: 0.8, y: 0.6 })
            compare(saved.items[1].keys.right, "KeyD")
            verify(saved.items[1].labels === undefined)
        }

        function test_a_new_tap_waits_for_its_key() {
            editor.addTap(0.5, 0.25)
            compare(editor.items.length, 3)
            compare(editor.selected, 2)
            compare(editor.waiting, "tap")
            press("KeyQ", Qt.Key_Q)
            compare(editor.waiting, "")
            compare(editor.items[2].key, "KeyQ")
            compare(editor.items[2].label, "Q")
        }

        function test_escape_cancels_the_wait_and_keeps_the_key() {
            editor.selected = 0
            keyClick(Qt.Key_Return)
            compare(editor.waiting, "tap")
            keyClick(Qt.Key_Escape)
            compare(editor.waiting, "")
            compare(editor.items[0].key, "KeyE")
        }

        function test_a_key_moves_from_the_item_that_had_it() {
            editor.addTap(0.5, 0.5)
            press("KeyW", Qt.Key_W)
            compare(editor.items[2].key, "KeyW")
            // The joystick lets go of W.
            compare(editor.items[1].keys.up, "")
            compare(editor.items[1].labels.up, "")
        }

        function test_the_switch_key_is_refused() {
            editor.addTap(0.5, 0.5)
            press("Backquote", Qt.Key_QuoteLeft)
            compare(editor.waiting, "tap")
            compare(editor.items[2].key, "")
            verify(editor.help.indexOf("`") >= 0)
        }

        function test_a_joystick_takes_its_four_keys_in_order() {
            editor.selected = 1
            keyClick(Qt.Key_Return)
            compare(editor.waiting, "up")
            press("ArrowUp", Qt.Key_Up)
            compare(editor.waiting, "left")
            press("ArrowLeft", Qt.Key_Left)
            press("ArrowDown", Qt.Key_Down)
            press("ArrowRight", Qt.Key_Right)
            compare(editor.waiting, "")
            compare(editor.items[1].keys, { up: "ArrowUp", left: "ArrowLeft", down: "ArrowDown", right: "ArrowRight" })
            // Mouse buttons are for taps.
            editor.startWait()
            verify(!editor.bindButton(Qt.RightButton))
            compare(editor.waiting, "up")
        }

        function test_a_tap_takes_a_mouse_button() {
            editor.selected = 0
            editor.startWait()
            verify(editor.bindButton(Qt.RightButton))
            compare(editor.items[0].key, "MouseRight")
        }

        function test_tab_picks_and_the_arrows_nudge() {
            keyClick(Qt.Key_Tab)
            compare(editor.selected, 0)
            keyClick(Qt.Key_Tab)
            compare(editor.selected, 1)
            keyClick(Qt.Key_Tab)
            compare(editor.selected, 0)
            keyClick(Qt.Key_Backtab, Qt.ShiftModifier)
            compare(editor.selected, 1)

            keyClick(Qt.Key_Right)
            fuzzyCompare(editor.items[1].x, 0.21, 1e-6)
            keyClick(Qt.Key_Up, Qt.ShiftModifier)
            fuzzyCompare(editor.items[1].y, 0.65, 1e-6)
            // Never off the picture.
            for (let i = 0; i < 30; ++i)
                keyClick(Qt.Key_Left, Qt.ShiftModifier)
            compare(editor.items[1].x, 0)
        }

        function test_delete_removes_and_ctrl_z_brings_it_back() {
            editor.selected = 0
            keyClick(Qt.Key_Delete)
            compare(editor.items.length, 1)
            compare(editor.items[0].type, "joystick")
            keyClick(Qt.Key_Z, Qt.ControlModifier)
            compare(editor.items.length, 2)
            compare(editor.items[0].key, "KeyE")
            // Nothing left to undo: nothing happens.
            keyClick(Qt.Key_Z, Qt.ControlModifier)
            compare(editor.items.length, 2)
        }

        function test_a_new_joystick_takes_wasd() {
            editor.addTap(0.4, 0.4)
            press("KeyD", Qt.Key_D)
            compare(editor.items[2].key, "KeyD")
            editor.addJoystick(0.3, 0.8)
            compare(editor.items.length, 4)
            compare(editor.items[3].keys.right, "KeyD")
            compare(editor.items[2].key, "")
        }

        function test_a_profile_needs_a_name() {
            editor.name = "   "
            editor.finish()
            compare(editor.savedJson.length, 0)
            verify(editor.refusal.length > 0)
        }

        function test_cancel_says_so() {
            editor.cancelled()
            compare(editor.cancels, 1)
        }

        // The keyboard reaches the name, Done and Cancel too.
        function test_ctrl_s_saves_like_done() {
            keyClick(Qt.Key_S, Qt.ControlModifier)
            compare(editor.savedJson.length, 1)
            compare(JSON.parse(editor.savedJson[0]).name, "Wild Rift")
        }

        function test_f2_edits_the_name_and_ctrl_s_saves_from_there() {
            keyClick(Qt.Key_F2)
            verify(editor.editingName)
            keyClick(Qt.Key_X)
            compare(editor.name, "x")
            keyClick(Qt.Key_S, Qt.ControlModifier)
            compare(editor.savedJson.length, 1)
            compare(JSON.parse(editor.savedJson[0]).name, "x")
        }

        // Unsaved changes are asked about first; Esc on the prompt keeps editing.
        function test_escape_asks_before_discarding_changes() {
            editor.selected = 0
            keyClick(Qt.Key_Right)
            keyClick(Qt.Key_Escape)
            compare(editor.selected, -1)
            keyClick(Qt.Key_Escape)
            verify(editor.confirmingDiscard)
            compare(editor.cancels, 0)
            const keep = findItem(editor, (i) => i.objectName === "keepEditingButton")
            const discard = findItem(editor, (i) => i.objectName === "discardButton")
            verify(keep.activeFocus)

            // Esc keeps editing, with the change still there.
            keyClick(Qt.Key_Escape)
            verify(!editor.confirmingDiscard)
            compare(editor.cancels, 0)
            verify(editor.activeFocus)
            fuzzyCompare(editor.items[0].x, 0.81, 1e-6)

            // Enter on the focused Keep editing does the same.
            keyClick(Qt.Key_Escape)
            verify(editor.confirmingDiscard)
            keyClick(Qt.Key_Return)
            verify(!editor.confirmingDiscard)
            compare(editor.cancels, 0)
            verify(!keep.activeFocus)
            keyClick(Qt.Key_Tab)
            compare(editor.selected, 0)
            keyClick(Qt.Key_Escape)

            // Tab reaches Discard, and Enter there throws the change away.
            keyClick(Qt.Key_Escape)
            keyClick(Qt.Key_Tab)
            verify(discard.activeFocus)
            keyClick(Qt.Key_Tab)
            verify(keep.activeFocus)
            keyClick(Qt.Key_Backtab, Qt.ShiftModifier)
            verify(discard.activeFocus)
            keyClick(Qt.Key_Return)
            verify(!editor.confirmingDiscard)
            compare(editor.cancels, 1)
            compare(editor.savedJson.length, 0)
        }

        function test_cancel_asks_only_with_changes() {
            editor.requestCancel()
            compare(editor.cancels, 1)
            verify(!editor.confirmingDiscard)

            editor.begin(profile)
            editor.name = "Renamed"
            editor.requestCancel()
            verify(editor.confirmingDiscard)
            compare(editor.cancels, 1)
            mouseClick(findItem(editor, (i) => i.objectName === "discardButton"))
            compare(editor.cancels, 2)

            // A change undone is nothing to lose.
            editor.begin(profile)
            editor.selected = 0
            keyClick(Qt.Key_Delete)
            keyClick(Qt.Key_Z, Qt.ControlModifier)
            editor.requestCancel()
            verify(!editor.confirmingDiscard)
            compare(editor.cancels, 3)
        }

        function test_escape_clears_the_selection_then_cancels() {
            editor.selected = 0
            keyClick(Qt.Key_Escape)
            compare(editor.selected, -1)
            compare(editor.cancels, 0)
            keyClick(Qt.Key_Escape)
            compare(editor.cancels, 1)
            compare(editor.savedJson.length, 0)
        }

        function test_items_have_accessible_names() {
            const tap = findItem(editor, (i) => i.stick === false && i.chosen !== undefined)
            verify(tap !== null)
            compare(tap.Accessible.name, "Tap, key E, 80% across, 60% down")
            const stick = findItem(editor, (i) => i.stick === true && i.chosen !== undefined)
            compare(stick.Accessible.name, "Joystick, keys W, A, S, D, 20% across, 70% down")
        }

        function findItem(item, pred) {
            if (!item)
                return null
            if (pred(item))
                return item
            const kids = item.children || []
            for (let i = 0; i < kids.length; ++i) {
                const found = findItem(kids[i], pred)
                if (found)
                    return found
            }
            return null
        }
    }
}
