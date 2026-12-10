// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import QtTest
import app.nectarlink

// The Shelf's edge indicator (#1239): a bar over the screen-edge trigger,
// Neutral or Accent, shown while the trigger is armed and the Shelf is
// closed. It's held by a plain QtObject, as in App.qml, where it used to be
// made but never shown.
Item {
    id: root

    QtObject {
        id: host
        property rect zone: Qt.rect(0, 0, 0, 0)
        property string style: "off"
        property bool shelfOpen: false
        readonly property ShelfEdgeIndicator indicator: ShelfEdgeIndicator {
            zone: host.zone
            style: host.style
            shelfOpen: host.shelfOpen
        }
    }

    TestCase {
        name: "ShelfEdgeIndicator"
        when: windowShown

        function init() {
            host.zone = Qt.rect(0, 0, 0, 0)
            host.style = "off"
            host.shelfOpen = false
        }

        function armed(style) {
            host.style = style
            host.zone = Qt.rect(1916, 270, 4, 540)
            tryVerify(() => host.indicator.window !== null)
            return host.indicator.window
        }

        function test_neutral_shows_a_bar_over_the_trigger() {
            const bar = armed("neutral")
            tryCompare(bar, "visible", true)
            compare(bar.x, 1916)
            compare(bar.y, 270)
            compare(bar.width, 4)
            compare(bar.height, 540)
            verify(Qt.colorEqual(bar.color, Theme.outlineVariant))
            verify(bar.flags & Qt.WindowTransparentForInput)
            verify(bar.flags & Qt.WindowStaysOnTopHint)
        }

        function test_accent_uses_the_accent_colour() {
            const bar = armed("accent")
            tryCompare(bar, "visible", true)
            verify(Qt.colorEqual(bar.color, Theme.primary))
        }

        function test_it_follows_the_trigger_when_settings_move_it() {
            const bar = armed("neutral")
            host.zone = Qt.rect(0, 100, 8, 300)
            compare(bar.x, 0)
            compare(bar.y, 100)
            compare(bar.width, 8)
            compare(bar.height, 300)
        }

        function test_off_shows_nothing() {
            host.zone = Qt.rect(1916, 270, 4, 540)
            host.style = "off"
            wait(50)
            compare(host.indicator.window, null)
        }

        function test_nothing_without_a_trigger() {
            // Edge activation off, or waiting for a full-screen app.
            host.style = "accent"
            wait(50)
            compare(host.indicator.window, null)
        }

        function test_it_goes_while_the_shelf_is_open_and_comes_back() {
            armed("neutral")
            host.shelfOpen = true
            tryVerify(() => host.indicator.window === null)
            host.shelfOpen = false
            tryVerify(() => host.indicator.window !== null)
            tryCompare(host.indicator.window, "visible", true)
        }
    }
}
