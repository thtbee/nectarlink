// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink
import "../../qml/setup" as SetupParts

// Setup's choice between everyone on the PC and only this account (#901), by
// mouse, keyboard and screen reader.
Item {
    id: root
    width: 600
    height: 200

    SetupParts.WhoChoices {
        id: choices
        anchors.centerIn: parent
        ink: "#1F1B16"
        muted: "#6B5E52"
        track: "#14000000"
        panel: "#FFFFFF"
        focusColor: "#8A5100"
    }

    TestCase {
        name: "SetupWho"
        when: windowShown

        readonly property Item everyone: findChild(choices, "everyoneChoice")
        readonly property Item onlyMe: findChild(choices, "onlyMeChoice")

        function init() { Setup.onlyMe = false }

        function test_a_click_chooses() {
            verify(everyone.Accessible.checked && !onlyMe.Accessible.checked)
            mouseClick(onlyMe)
            verify(Setup.onlyMe)
            verify(!everyone.Accessible.checked && onlyMe.Accessible.checked)
            mouseClick(onlyMe)
            verify(Setup.onlyMe, "it stays chosen")
            mouseClick(everyone)
            verify(!Setup.onlyMe)
        }

        function test_the_arrows_go_to_the_other_one_and_tab_to_the_chosen_one() {
            verify(everyone.activeFocusOnTab && !onlyMe.activeFocusOnTab)
            everyone.forceActiveFocus()
            keyClick(Qt.Key_Right)
            verify(Setup.onlyMe && onlyMe.activeFocus)
            verify(!everyone.activeFocusOnTab && onlyMe.activeFocusOnTab)
            keyClick(Qt.Key_Left)
            verify(!Setup.onlyMe && everyone.activeFocus)
        }

        function test_a_screen_reader_hears_two_choices() {
            compare(everyone.Accessible.role, Accessible.RadioButton)
            compare(everyone.Accessible.name, "For everyone")
            compare(onlyMe.Accessible.name, "Only for me")
            onlyMe.Accessible.pressAction()
            verify(Setup.onlyMe)
        }

        function test_choosing_moves_nothing() {
            const before = choices.width
            mouseClick(onlyMe)
            compare(choices.width, before)
        }
    }
}
