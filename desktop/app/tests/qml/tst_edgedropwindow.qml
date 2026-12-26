// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The pill at the screen edge while files are dragged there: what it says
// before and after the drop, which edge it sits at, and that it closes when
// the drag leaves or a moment after the drop.
Item {
    id: root
    width: 200
    height: 100

    Loader {
        id: loader
        active: false
        sourceComponent: Component { EdgeDropWindow {} }
    }
    readonly property var pill: loader.item

    TestCase {
        name: "EdgeDropWindow"
        when: windowShown

        function init() {
            failOnWarning(/TypeError|ReferenceError|Binding loop/)
            Preferences.screenEdgeDropSide = "right"
            ClipboardOverlays.edgeDropPhoneName = "Pixel"
            ClipboardOverlays.edgeDropOnline = true
            ClipboardOverlays.edgeDropOpenOnDevice = false
            ClipboardOverlays.edgeDropFileCount = 0
            ClipboardOverlays.edgeDropSent = false
            ClipboardOverlays.edgeDropHovering = true
            ClipboardOverlays.edgeDropOpen = true
            loader.active = true
            verify(root.pill !== null)
        }

        function cleanup() {
            loader.active = false
            ClipboardOverlays.edgeDropHovering = false
            ClipboardOverlays.edgeDropSent = false
            ClipboardOverlays.edgeDropOpen = false
            ClipboardOverlays.edgeDropPhoneName = ""
            Preferences.screenEdgeDropSide = "right"
        }

        function test_it_says_what_a_drop_does() {
            verify(root.pill.shown)
            compare(root.pill.pillLabel, "Drop to send to Pixel")
            ClipboardOverlays.edgeDropOpenOnDevice = true
            compare(root.pill.pillLabel, "Drop to send and open on Pixel")
            ClipboardOverlays.edgeDropOnline = false
            compare(root.pill.pillLabel, "No phone connected")
        }

        function test_it_sits_at_the_chosen_edge() {
            const right = root.pill.x
            Preferences.screenEdgeDropSide = "left"
            compare(root.pill.side, "left")
            verify(root.pill.x < right, root.pill.x + " and " + right)
        }

        function test_it_closes_when_the_drag_leaves() {
            ClipboardOverlays.edgeDropHovering = false
            tryVerify(() => !ClipboardOverlays.edgeDropOpen)
        }

        function test_after_the_drop_it_says_so_then_closes() {
            ClipboardOverlays.edgeDropFileCount = 3
            ClipboardOverlays.edgeDropSent = true
            ClipboardOverlays.edgeDropHovering = false
            verify(root.pill.shown, "still there once the drag is over")
            verify(ClipboardOverlays.edgeDropOpen)
            compare(root.pill.pillLabel, "Sending 3 items to Pixel")
            ClipboardOverlays.edgeDropFileCount = 1
            compare(root.pill.pillLabel, "Sending to Pixel")
            tryVerify(() => !ClipboardOverlays.edgeDropOpen, 5000, "it goes by itself")
        }
    }
}
