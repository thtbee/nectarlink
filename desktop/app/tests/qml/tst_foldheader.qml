// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A one-page Settings header (#813) works from the keyboard and tells a
// screen reader whether its section is open; its problem chip has words,
// not just a color.
Item {
    id: root
    width: 640
    height: 200

    FoldHeader {
        id: header
        width: 600
        iconPath: StrokeIcons.settingsCall
        title: "Calls"
        subtitle: "Answer and place calls on this PC"
        onToggled: open = !open
    }

    SignalSpy {
        id: toggledSpy
        target: header
        signalName: "toggled"
    }

    TestCase {
        name: "FoldHeader"
        when: windowShown

        function init() {
            header.open = false
            header.chipKind = ""
            header.chipText = ""
            header.width = 600
            toggledSpy.clear()
            header.forceActiveFocus()
        }

        function test_enter_and_space_toggle() {
            keyClick(Qt.Key_Return)
            verify(header.open)
            keyClick(Qt.Key_Space)
            verify(!header.open)
            compare(toggledSpy.count, 2)
        }

        function test_right_opens_and_left_folds_only() {
            keyClick(Qt.Key_Left)
            verify(!header.open)
            keyClick(Qt.Key_Right)
            verify(header.open)
            keyClick(Qt.Key_Right)
            verify(header.open)
            keyClick(Qt.Key_Left)
            verify(!header.open)
            compare(toggledSpy.count, 2)
        }

        function test_a_click_toggles() {
            mouseClick(header)
            verify(header.open)
        }

        function test_a_screen_reader_hears_the_state_and_the_problem() {
            compare(header.Accessible.role, Accessible.Button)
            compare(header.Accessible.name, "Calls")
            verify(header.Accessible.expandable)
            verify(!header.Accessible.expanded)
            header.open = true
            verify(header.Accessible.expanded)
            header.chipKind = "need"
            header.chipText = "Needs permission"
            compare(header.Accessible.description, "Answer and place calls on this PC. Needs permission")
        }

        function test_the_chip_moves_under_the_subtitle_when_narrow() {
            header.chipKind = "limited"
            header.chipText = "Limited"
            header.width = 600
            const wide = header.implicitHeight
            header.width = 380
            verify(header.narrow)
            verify(header.implicitHeight > wide)
        }
    }
}
