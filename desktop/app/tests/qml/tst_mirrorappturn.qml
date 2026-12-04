// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// An app window follows an app that only runs one way up (#126), but not one
// that keeps turning back (#1040): the phone flipped the picture between
// portrait and landscape several times a second, and each flip turned the
// window and sent the phone another resize.
Item {
    id: root
    width: 200
    height: 200

    MirrorWindow {
        id: mirror
        mirrorKey: "app"
    }

    TestCase {
        name: "MirrorAppTurn"
        when: windowShown

        property string windows: ""

        function find(item, pred) {
            if (!item)
                return null
            if (pred(item))
                return item
            const kids = item.children || []
            for (let i = 0; i < kids.length; ++i) {
                const found = find(kids[i], pred)
                if (found)
                    return found
            }
            return null
        }
        function video() {
            return find(mirror.contentItem, (i) => i.stream === "app" && i.frosted === false)
        }
        function portrait() {
            return mirror.width < mirror.height
        }
        function state() {
            return `window ${mirror.width}x${mirror.height}, picture ${mirror.frame.width}x${mirror.frame.height}, `
                + `resizing ${mirror.resizing}, quick turns ${mirror.quickTurns}, resizes ${Mirror.resizes}`
        }
        // The phone's picture takes a shape, and the window settles: a turn
        // has sent its resize (see resizeTimer) by the time it isn't resizing.
        function picture(w, h) {
            video().frameSize = Qt.size(w, h)
            tryVerify(() => !mirror.resizing, 1500, state())
            wait(50)
        }

        function initTestCase() {
            windows = Mirror.windows
            Mirror.windows = JSON.stringify([{
                key: "app", name: "Pixel", title: "Statistics", phase: "showing", online: true,
                canControl: true, app: true
            }])
            picture(1120, 1920)
            tryVerify(() => mirror.sized && mirror.readyForResize)
            verify(portrait(), state())
        }

        function cleanupTestCase() {
            Mirror.windows = windows
        }

        function test_an_app_that_keeps_turning_back_stops_turning_the_window() {
            const resizes = Mirror.resizes
            // The app turns the display, and turns it back: the window follows both.
            picture(1920, 1120)
            verify(!portrait(), state())
            picture(1120, 1920)
            verify(portrait(), state())
            compare(Mirror.resizes, resizes + 2)
            // Again at once: the window keeps its shape and asks for nothing.
            for (let i = 0; i < 4; ++i) {
                picture(1920, 1120)
                verify(portrait(), state())
                picture(1120, 1920)
                verify(portrait(), state())
            }
            compare(Mirror.resizes, resizes + 2, state())
            verify(!mirror.resizing, state())

            // Once the app has settled for a while, a turn is followed again.
            wait(mirror.quickTurnMs + 100)
            picture(1920, 1120)
            verify(!portrait(), state())
            compare(Mirror.resizes, resizes + 3)
        }
    }
}
