// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A window moved to a monitor with another display scale (#1260). Qt walks
// every item in the window and reloads images as it goes; Home's phone
// picture isn't cached, so it's Loading again for a moment, and its layer
// went off in the middle of that walk. That deleted the items the layer is
// drawn with, which the walk then read, and the app crashed.
//
// scripts/qml-tests.ps1 runs this folder again with two screens, the second
// at twice the scale (screens.json); with one screen it's skipped.
Item {
    id: root
    width: 100
    height: 100

    readonly property string png: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEUlEQVR4nGP4v4DhPwgzwBgAX4oKeUfxrOMAAAAASUVORK5CYII="

    Window {
        id: win
        width: 400
        height: 240
        visible: true

        PhoneFront {
            id: front
            slotHeight: 156
            battery: 64
            // No crossfade (reduced motion, or the window being resized):
            // the picture goes the moment it's Loading.
            animate: false
            picture: root.png
        }
    }

    TestCase {
        name: "ScaleChange"
        when: windowShown

        function init() {
            if (Qt.application.screens.length < 2)
                skip("Needs two screens with different scales (scripts/qml-tests.ps1)")
            win.screen = Qt.application.screens[0]
            tryVerify(() => front.showsPicture)
            tryVerify(() => front.wallpaper.layer.enabled)
        }

        function test_the_phone_picture_layer_stays_on_through_a_scale_change() {
            const layer = front.wallpaper.layer
            const scale = win.devicePixelRatio
            let moving = false
            let wentOff = false
            const watch = (enabled) => { if (moving && !enabled) wentOff = true }
            layer.enabledChanged.connect(watch)
            moving = true
            win.screen = Qt.application.screens[1]
            moving = false
            layer.enabledChanged.disconnect(watch)

            verify(win.devicePixelRatio !== scale, "the window's scale changed")
            verify(!front.showsPicture, "the picture reloaded at the new scale")
            verify(!wentOff, "the layer stayed on while Qt went through the window")
            // Then the picture is back, in its layer.
            tryVerify(() => front.showsPicture)
            tryVerify(() => front.wallpaper.layer.enabled)
        }

        function test_moving_back_and_forth_keeps_the_picture() {
            for (let i = 0; i < 3; ++i) {
                win.screen = Qt.application.screens[1]
                win.screen = Qt.application.screens[0]
            }
            tryVerify(() => front.showsPicture)
            tryVerify(() => front.wallpaper.layer.enabled)
        }
    }
}
