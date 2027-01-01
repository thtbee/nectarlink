// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The menu every page opens on a right-click or from the keyboard: Escape and
// a click outside close it, it opens again after either, focus goes back to
// what opened it, the arrow keys skip what can't be picked, and in a
// right-to-left language it opens to the left of the pointer.
Item {
    id: root
    width: 640
    height: 420

    readonly property var actions: [
        { key: "open", label: "Open" },
        { separator: true },
        { key: "save", label: "Save", enabled: false },
        { key: "remove", label: "Remove", danger: true }
    ]

    Item {
        id: opener
        x: 300
        y: 40
        width: 60
        height: 30
        activeFocusOnTab: true
    }
    // Under the menu: what a click meant for it reaches once that's closing.
    MouseArea {
        id: beneath
        property int clicks: 0
        anchors.fill: parent
        onClicked: clicks++
    }
    ContextMenu { id: menu }
    SignalSpy { id: chosen; target: menu; signalName: "chosen" }

    TestCase {
        name: "ContextMenu"
        when: windowShown

        function init() {
            root.LayoutMirroring.enabled = false
            root.LayoutMirroring.childrenInherit = true
            menu.close()
            menu.returnFocus = null
            chosen.clear()
            opener.forceActiveFocus(Qt.TabFocusReason)
        }

        function cleanup() {
            root.LayoutMirroring.enabled = false
        }

        // The entry with keyboard focus, by its label ("" when none has it).
        function focused() {
            const item = root.Window.activeFocusItem
            return item && item.modelData !== undefined ? item.modelData.label : ""
        }

        function openFromKeyboard() {
            menu.openAt(opener, 0, opener.height, root.actions, true)
            verify(menu.opened)
            tryVerify(() => focused() === "Open", 2000, "the first entry has focus")
        }

        function test_escape_closes_it_gives_focus_back_and_it_opens_again() {
            for (let round = 0; round < 2; round++) {
                openFromKeyboard()
                keyClick(Qt.Key_Escape)
                verify(!menu.opened, "closed, round " + round)
                verify(opener.activeFocus, "focus is back on what opened it, round " + round)
            }
            compare(chosen.count, 0)
        }

        function test_a_click_outside_closes_it_and_it_opens_again() {
            for (let round = 0; round < 2; round++) {
                menu.openAt(opener, 0, opener.height, root.actions, false)
                verify(menu.opened)
                waitForPolish(root.Window.window)
                mouseClick(root, 4, root.height - 4)
                verify(!menu.opened, "closed, round " + round)
            }
            compare(chosen.count, 0)
        }

        function test_the_arrow_keys_skip_what_cant_be_picked() {
            openFromKeyboard()
            keyClick(Qt.Key_Down)
            compare(focused(), "Remove", "past the line and Save, which is off")
            keyClick(Qt.Key_Down)
            compare(focused(), "Remove", "the last one keeps it")
            keyClick(Qt.Key_Up)
            compare(focused(), "Open")
            keyClick(Qt.Key_Down)
            keyClick(Qt.Key_Return)
            verify(!menu.opened)
            compare(chosen.count, 1)
            compare(chosen.signalArguments[0][0], "remove")
        }

        // `opened` answers at once; the menu fades behind it, out of the way.
        function test_it_goes_without_being_in_the_way_and_nothing_stays() {
            Appearance.reduceMotion = false
            menu.openAt(opener, 0, opener.height, root.actions, false)
            tryVerify(() => !menu.cardItem.on, 2000, "no picture of it at rest")
            compare(menu.cardItem.opacity, 1)
            menu.close()
            verify(!menu.opened && menu.shown && menu.visible, "still seen")
            const before = beneath.clicks
            mouseClick(root, menu.cardItem.x + 20, menu.cardItem.y + 20)
            compare(beneath.clicks, before + 1)
            menu.openAt(opener, 0, opener.height, root.actions, false)
            verify(menu.opened, "and opens again in the middle of it")
            menu.close()
            tryVerify(() => !menu.shown && !menu.visible, 2000)
            Appearance.reduceMotion = true
        }

        function test_it_opens_away_from_the_text_side() {
            menu.openAt(opener, 0, opener.height, root.actions, false)
            compare(menu.cardItem.x, opener.x, "to the right of the pointer")
            menu.close()
            root.LayoutMirroring.enabled = true
            menu.openAt(opener, 0, opener.height, root.actions, false)
            tryCompare(menu.cardItem, "x", opener.x - menu.cardWidth, 2000, "to its left in a right-to-left language")
        }
    }
}
