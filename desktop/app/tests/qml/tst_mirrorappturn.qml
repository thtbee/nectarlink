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

    // Made once the app's window is in Mirror.windows, as the app opens one:
    // sooner, it would take the phone's whole screen for its first picture.
    Component {
        id: windowComponent
        MirrorWindow {
            mirrorKey: "app"
        }
    }
    property var mirror: null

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
            return `window ${mirror.width}x${mirror.height} (picture area ${mirror.picWidth}x${mirror.picHeight}), `
                + `picture ${mirror.frame.width}x${mirror.frame.height}, resizing ${mirror.resizing}, `
                + `full screen ${mirror.fullscreenGeometry}, quick turns ${mirror.quickTurns}, resizes ${Mirror.resizes}`
        }
        // The phone's picture takes a shape, and the window settles: a turn
        // has sent its resize (see resizeTimer) by the time it isn't resizing.
        function picture(w, h) {
            video().frameSize = Qt.size(w, h)
            for (let i = 0; i < 80 && mirror.resizing; ++i)
                wait(50)
            verify(!mirror.resizing, state())
            wait(50)
        }

        function initTestCase() {
            windows = Mirror.windows
            Mirror.windows = JSON.stringify([{
                key: "app", name: "Pixel", title: "Statistics", phase: "showing", online: true,
                canControl: true, app: true
            }])
            mirror = windowComponent.createObject(root)
            // The window takes the shape of the phone's first picture.
            video().frameSize = Qt.size(1080, 2399)
            tryVerify(() => mirror.sized && mirror.readyForResize && !mirror.resizing, 3000, "sized")
            wait(400)
            verify(portrait(), state())
            // Room for the window's own settling between pictures on a slow machine.
            mirror.quickTurnMs = 10000
        }

        function cleanupTestCase() {
            mirror.destroy()
            Mirror.windows = windows
        }

        function test_an_app_that_keeps_turning_back_stops_turning_the_window() {
            const resizes = Mirror.resizes
            // The app turns the display, and turns it back: the window follows both.
            picture(2400, 1080)
            verify(!portrait(), state())
            picture(1080, 2400)
            verify(portrait(), state())
            compare(Mirror.resizes, resizes + 2, state())
            // Again at once: the window keeps its shape and asks for nothing.
            for (let i = 0; i < 4; ++i) {
                picture(2400, 1080)
                verify(portrait(), state())
                picture(1080, 2400)
                verify(portrait(), state())
            }
            compare(Mirror.resizes, resizes + 2, state())
            verify(!mirror.resizing, state())

            // Once the app has settled for a while, a turn is followed again.
            mirror.quickTurnMs = 500
            wait(600)
            picture(2400, 1080)
            verify(!portrait(), state())
            compare(Mirror.resizes, resizes + 3, state())
        }
    }
}
