// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import QtTest
import app.nectarlink

// The Shelf's edge indicator (#1239): a bar over the screen-edge trigger,
// Neutral or Accent, shown while the trigger is armed and the Shelf is
// closed. It's held by a plain QtObject, as in App.qml, where it used to be
// made but never shown. It's never shown anywhere but over the trigger: a
// bar given another size, or a trigger off every screen, stays hidden
// (#1353, a large grey window after a restart).
Item {
    id: root

    readonly property var oneScreen: [{ virtualX: 0, virtualY: 0, width: 1920, height: 1080 }]

    QtObject {
        id: host
        property rect zone: Qt.rect(0, 0, 0, 0)
        property string style: "off"
        property bool shelfOpen: false
        property var screens: root.oneScreen
        // Where the bar was each time it was shown.
        property var shownAt: []
        // Each time the bar reported a place while visible anywhere but over
        // its trigger.
        property var misplaced: []

        function record(bar) {
            if (bar.visible)
                host.shownAt = host.shownAt.concat([Qt.rect(bar.x, bar.y, bar.width, bar.height)])
        }

        function check(bar) {
            if (bar.visible && !host.indicator.fits(bar, host.zone))
                host.misplaced = host.misplaced.concat([Qt.rect(bar.x, bar.y, bar.width, bar.height)])
        }

        readonly property ShelfEdgeIndicator indicator: ShelfEdgeIndicator {
            zone: host.zone
            style: host.style
            shelfOpen: host.shelfOpen
            screens: host.screens
            onObjectAdded: (index, bar) => {
                host.record(bar)
                bar.visibleChanged.connect(() => host.record(bar))
                // After the bar's own handlers, which run first.
                for (const changed of [bar.xChanged, bar.yChanged, bar.widthChanged, bar.heightChanged,
                                       bar.visibleChanged])
                    changed.connect(() => host.check(bar))
            }
        }
    }

    TestCase {
        name: "ShelfEdgeIndicator"
        when: windowShown

        function init() {
            host.zone = Qt.rect(0, 0, 0, 0)
            host.style = "off"
            host.shelfOpen = false
            host.screens = root.oneScreen
            host.shownAt = []
            host.misplaced = []
        }

        function armed(style) {
            host.style = style
            host.zone = Qt.rect(1916, 270, 4, 540)
            tryVerify(() => host.indicator.window !== null)
            return host.indicator.window
        }

        function hidden() {
            const bar = host.indicator.window
            return bar === null || !bar.visible
        }

        function onlyEverShownOver(rect) {
            verify(host.shownAt.length > 0)
            for (const at of host.shownAt) {
                compare(at.x, rect.x)
                compare(at.y, rect.y)
                compare(at.width, rect.width)
                compare(at.height, rect.height)
            }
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
            tryCompare(bar, "visible", true)
            host.zone = Qt.rect(0, 100, 8, 300)
            tryCompare(bar, "x", 0)
            tryCompare(bar, "y", 100)
            tryCompare(bar, "width", 8)
            tryCompare(bar, "height", 300)
            tryCompare(bar, "visible", true)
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
            verify(hidden())
            compare(host.shownAt.length, 0)
        }

        function test_it_goes_while_the_shelf_is_open_and_comes_back() {
            const bar = armed("neutral")
            tryCompare(bar, "visible", true)
            host.shelfOpen = true
            tryVerify(hidden)
            host.shelfOpen = false
            tryVerify(() => host.indicator.window !== null)
            tryCompare(host.indicator.window, "visible", true)
        }

        function test_it_is_never_shown_before_it_has_its_place() {
            // The style first and the trigger after, as at start-up: the bar
            // exists before its trigger and shows only once it's over it.
            host.style = "neutral"
            wait(50)
            verify(hidden())
            host.zone = Qt.rect(1916, 270, 4, 540)
            tryCompare(host.indicator.window, "visible", true)
            onlyEverShownOver(Qt.rect(1916, 270, 4, 540))
        }

        function test_a_bar_resized_from_outside_hides_and_goes_back() {
            const bar = armed("neutral")
            tryCompare(bar, "visible", true)
            // As Windows did after a restart (#1353): the size the bar was
            // given no longer matches its trigger.
            bar.width = 3033
            bar.height = 1851
            tryCompare(bar, "width", 4)
            tryCompare(bar, "height", 540)
            tryCompare(bar, "visible", true)
            onlyEverShownOver(Qt.rect(1916, 270, 4, 540))
            compare(host.misplaced.length, 0)
        }

        function test_a_bar_moved_from_outside_hides_and_goes_back() {
            const bar = armed("accent")
            tryCompare(bar, "visible", true)
            bar.x = 45
            tryCompare(bar, "x", 1916)
            tryCompare(bar, "visible", true)
            onlyEverShownOver(Qt.rect(1916, 270, 4, 540))
            compare(host.misplaced.length, 0)
        }

        function test_no_screen_keeps_it_hidden_until_one_comes() {
            // While the displays come up after a restart, Qt may know none.
            host.screens = []
            host.style = "neutral"
            host.zone = Qt.rect(1916, 270, 4, 540)
            wait(50)
            verify(hidden())
            compare(host.shownAt.length, 0)
            host.screens = root.oneScreen
            tryCompare(host.indicator.window, "visible", true)
            onlyEverShownOver(Qt.rect(1916, 270, 4, 540))
        }

        function test_a_trigger_off_every_screen_stays_hidden() {
            // A sample from a screen that has since gone or changed size.
            host.style = "neutral"
            host.zone = Qt.rect(3836, 540, 4, 1080)
            wait(50)
            verify(hidden())
            compare(host.shownAt.length, 0)
        }

        function test_it_hides_when_its_screen_goes() {
            const bar = armed("neutral")
            tryCompare(bar, "visible", true)
            host.screens = []
            tryCompare(bar, "visible", false)
        }

        function test_onScreen_needs_the_whole_trigger_on_one_screen() {
            const screens = [{ virtualX: 0, virtualY: 0, width: 1920, height: 1080 },
                             { virtualX: 1920, virtualY: 0, width: 2560, height: 1440 }]
            verify(host.indicator.onScreen(Qt.rect(1916, 270, 4, 540), screens))
            verify(host.indicator.onScreen(Qt.rect(4476, 0, 4, 1440), screens))
            verify(!host.indicator.onScreen(Qt.rect(1918, 270, 4, 540), screens))
            verify(!host.indicator.onScreen(Qt.rect(1916, 900, 4, 540), screens))
            verify(!host.indicator.onScreen(Qt.rect(0, 0, 4, 100), []))
            verify(!host.indicator.onScreen(Qt.rect(0, 0, 4, 100), null))
            verify(!host.indicator.onScreen(Qt.rect(0, 0, 4, 100), [{ virtualX: 0, virtualY: 0, width: 0, height: 0 }]))
        }
    }
}
