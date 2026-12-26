// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A SwitchBar reports the user's choice from a click on the switch or
// anywhere else on the row (once either way), fills in at the switch's pace,
// shows its caption only when there is one, and takes no input while greyed
// out.
Item {
    id: root
    width: 360
    height: 60

    SwitchBar {
        id: bar
        x: 10
        y: 8
        width: 320
        iconPath: Icons.video
        title: "Play on phone"
    }

    SignalSpy {
        id: toggled
        target: bar
        signalName: "toggled"
    }

    TestCase {
        name: "SwitchBar"
        when: windowShown

        function init() {
            bar.enabled = true
            bar.checked = false
            bar.caption = ""
            findChild(bar, "switchBarToggle").reject("")
            toggled.clear()
        }

        function test_a_click_on_the_switch_reports_on() {
            mouseClick(bar, bar.width - 30, bar.height / 2)
            compare(toggled.count, 1)
            compare(toggled.signalArguments[0][0], true)
            verify(!bar.checked, "the owner decides")
        }

        function test_a_click_anywhere_on_the_row_flips_it_once() {
            mouseClick(bar, 40, bar.height / 2)
            compare(toggled.count, 1)
            compare(toggled.signalArguments[0][0], true)
            verify(findChild(bar, "switchBarToggle").shownOn, "the switch moved with it")
        }

        function test_the_row_fills_in_with_the_switch() {
            compare(bar.tone, 0)
            bar.checked = true
            tryCompare(bar, "tone", 1)
            verify(Qt.colorEqual(bar.color, Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainer))
        }

        function test_a_greyed_out_bar_takes_no_click() {
            bar.enabled = false
            mouseClick(bar, bar.width - 30, bar.height / 2)
            mouseClick(bar, 40, bar.height / 2)
            compare(toggled.count, 0)
        }

        function test_the_caption_shows_only_when_set() {
            bar.caption = "Watching on Pixel"
            verify(hasText(bar, "Watching on Pixel"))
            bar.caption = ""
            verify(!hasText(bar, "Watching on Pixel"))
        }

        // Whether a visible text item under `item` shows `text`.
        function hasText(item, text) {
            for (let i = 0; i < item.children.length; i++) {
                const child = item.children[i]
                if (child.visible && child.text === text)
                    return true
                if (child.visible && hasText(child, text))
                    return true
            }
            return false
        }
    }
}
