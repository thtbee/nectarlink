// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The phone's camera in a window of its own (Discussion 941): it takes the
// picture's shape, turns only its own picture, stays on top on request,
// makes pictures only while it can show them, and comes back where it was.
Item {
    id: root
    width: 200
    height: 200

    Component {
        id: windowComponent
        CameraWindow {}
    }

    TestCase {
        name: "CameraWindow"
        when: windowShown

        property var win: null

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
        function button(w, label) {
            return find(w.contentItem, (i) => i.label === label && i.clicked !== undefined)
        }
        function video(w) {
            return find(w.contentItem, (i) => i.stream === "webcam")
        }
        function shapeIs(w, shape) {
            return Math.abs(w.width / w.height / shape - 1) < 0.03
        }

        function init() {
            Webcam.reset()
            win = createTemporaryObject(windowComponent, root)
            verify(win)
            video(win).frameSize = Qt.size(1280, 720)
            tryVerify(() => win.placed)
            tryVerify(() => shapeIs(win, 16 / 9))
        }

        function test_takes_the_pictures_shape() {
            // The phone held upright streams a tall picture.
            video(win).frameSize = Qt.size(1080, 1920)
            tryVerify(() => shapeIs(win, 9 / 16))
            verify(win.height > win.width)
            video(win).frameSize = Qt.size(1920, 1080)
            tryVerify(() => shapeIs(win, 16 / 9))
        }

        // The phone dropped out: said within two seconds, on the last picture,
        // long before the connection is given up.
        function test_a_stopped_picture_says_so_until_the_next_one() {
            const note = find(win.contentItem, (i) => i.objectName === "cameraStalled")
            verify(!note.visible)
            video(win).frames = 1
            verify(!win.stalled)
            tryVerify(() => note.visible, 4000)
            tryCompare(video(win), "opacity", 0.5)
            video(win).frames = 2
            verify(!note.visible, "a new picture: it goes on")
            Webcam.activeSource = "screen"
            wait(2200)
            verify(!win.stalled, "a phone's still screen sends nothing new, and that's fine")
        }

        function test_an_offline_phone_is_named_and_the_window_keeps_its_shape() {
            DeviceList.clear()
            DeviceList.append({ deviceId: "phone-1", name: "Pixel", kind: "phone", online: false })
            DeviceList.revision += 1
            try {
                video(win).frameSize = Qt.size(1080, 1920)
                tryVerify(() => shapeIs(win, 9 / 16))
                Webcam.phase = "idle"
                video(win).frameSize = Qt.size(0, 0)
                wait(50)
                verify(shapeIs(win, 9 / 16), "the last picture's shape")
                verify(find(win.contentItem, (i) => i.text === "Pixel is offline." && i.visible))
                const start = find(win.contentItem, (i) => i.text === "Start camera" && i.clicked !== undefined)
                verify(!start.visible, "nothing to start while it's away")
                DeviceList.setProperty(0, "online", true)
                DeviceList.revision += 1
                verify(start.visible)
            } finally {
                DeviceList.clear()
                DeviceList.revision += 1
            }
        }

        // White, but for one that's on: that has the theme's color for dark
        // surfaces, on a patch of it, as in the mirror window.
        function test_controls_over_the_picture_are_white_unless_on_in_every_theme() {
            const wasOnTop = win.onTop
            for (const look of ["bloom", "graphite", "hive"]) {
                Preferences.theme = look
                compare(button(win, Format.withKeys("Turn the picture (Ctrl+R)")).iconColor.toString(), "#ffffff", look)
                win.onTop = false
                const pin = button(win, "Keep on top")
                compare(pin.iconColor.toString(), "#ffffff", look)
                verify(!pin.lit, look)
                win.onTop = true
                verify(Qt.colorEqual(pin.iconColor, Theme.primaryOnDark), look)
                verify(pin.lit, look)
            }
            win.onTop = wasOnTop
            Preferences.theme = "bloom"
        }

        function test_turning_turns_only_this_window() {
            const turn = button(win, "Turn the picture (Ctrl+R)")
            verify(turn)
            turn.clicked()
            compare(win.turn, 90)
            compare(video(win).rotation, 90)
            verify(video(win).shapeTurned)
            tryVerify(() => shapeIs(win, 9 / 16))
            compare(Webcam.lastPlace.turn, 90)
            // The webcam's own picture isn't asked to change.
            compare(Webcam.cameraSets, 0)
            turn.clicked()
            turn.clicked()
            turn.clicked()
            compare(win.turn, 0)
            verify(!video(win).shapeTurned)
            tryVerify(() => shapeIs(win, 16 / 9))
        }

        function test_keeps_on_top_on_request() {
            verify(win.onTop)
            verify(win.flags & Qt.WindowStaysOnTopHint)
            verify(win.flags & Qt.FramelessWindowHint)
            button(win, "Don't keep on top").clicked()
            verify(!win.onTop)
            verify(!(win.flags & Qt.WindowStaysOnTopHint))
            verify(win.flags & Qt.FramelessWindowHint)
            compare(Webcam.lastPlace.onTop, false)
            button(win, "Keep on top").clicked()
            verify(win.flags & Qt.WindowStaysOnTopHint)
        }

        function controlsJson(tap) {
            return JSON.stringify({
                focus: { tap: tap, modes: ["continuous", "locked"], mode: "continuous", distance: 500 },
                exposure: null,
                whiteBalance: null
            })
        }

        function test_a_tap_focuses_the_camera_where_the_picture_was_tapped() {
            Webcam.controls = controlsJson(true)
            verify(win.canTapFocus)
            const picture = video(win)
            win.focusAtPoint(Qt.point(picture.width * 0.25, picture.height * 0.5), false)
            compare(Webcam.focusTaps.length, 1)
            fuzzyCompare(Webcam.focusTaps[0].x, 0.25, 0.01)
            fuzzyCompare(Webcam.focusTaps[0].y, 0.5, 0.01)
            verify(!Webcam.focusTaps[0].hold)
            // Pressed long, it keeps the focus there.
            win.focusAtPoint(Qt.point(picture.width * 0.5, picture.height * 0.75), true)
            compare(Webcam.focusTaps.length, 2)
            verify(Webcam.focusTaps[1].hold)
            const ring = find(win.contentItem, (i) => i.objectName === "cameraFocusRing")
            verify(ring)
            tryVerify(() => ring.visible)
            // Off the picture, nothing is asked.
            win.focusAtPoint(Qt.point(-10, 10), false)
            compare(Webcam.focusTaps.length, 2)
        }

        function test_a_tap_only_focuses_a_camera_that_can() {
            verify(!win.canTapFocus, "nothing said yet")
            Webcam.controls = controlsJson(false)
            verify(!win.canTapFocus, "no tap to focus")
            Webcam.controls = controlsJson(true)
            verify(win.canTapFocus)
            Webcam.activeSource = "screen"
            verify(!win.canTapFocus, "the phone's screen has no camera")
            Webcam.activeSource = "camera"
            Webcam.controls = "{\"focus\":null,\"exposure\":null,\"whiteBalance\":null}"
            verify(!win.canTapFocus, "fixed focus")
        }

        function test_switches_the_phones_camera() {
            button(win, "Use the front camera").clicked()
            compare(Webcam.camera, "front")
            button(win, "Use the back camera").clicked()
            compare(Webcam.camera, "back")
            compare(Webcam.cameraSets, 2)
        }

        function test_hides_camera_switch_when_streaming_phone_screen() {
            const btn = button(win, "Use the front camera")
            verify(btn)
            verify(btn.visible)
            Webcam.activeSource = "screen"
            verify(!btn.visible)
            Webcam.activeSource = "camera"
            verify(btn.visible)
        }

        function test_pictures_only_while_streaming_and_shown() {
            tryCompare(Webcam, "windowPreview", true)
            win.visible = false
            tryCompare(Webcam, "windowPreview", false)
            win.visible = true
            tryCompare(Webcam, "windowPreview", true)
            Webcam.phase = "idle"
            tryCompare(Webcam, "windowPreview", false)
            Webcam.phase = "streaming"
            tryCompare(Webcam, "windowPreview", true)
        }

        function test_a_stopped_camera_can_be_started_from_the_window() {
            Webcam.phase = "idle"
            const start = find(win.contentItem, (i) => i.text === "Start camera" && i.clicked !== undefined)
            verify(start)
            verify(start.visible)
            verify(!video(win).visible)
            start.clicked()
            compare(Webcam.openedFor, "phone-1")
            Webcam.phase = "asking"
            verify(!start.visible)
            Webcam.phase = "streaming"
            verify(video(win).visible)
        }

        function test_close_says_when_it_stops_the_camera() {
            Webcam.windowOwnsStream = true
            verify(button(win, "Close and stop the camera"))
            Webcam.windowOwnsStream = false
            const close = button(win, "Close")
            verify(close)
            close.clicked()
            compare(Webcam.closeCalls, 1)
        }

        function test_comes_back_where_it_was() {
            Webcam.place = JSON.stringify({ x: 40, y: 30, width: 400, height: 225, onTop: false, turn: 180 })
            const again = createTemporaryObject(windowComponent, root)
            verify(again)
            video(again).frameSize = Qt.size(1280, 720)
            tryVerify(() => again.placed)
            compare(again.turn, 180)
            verify(!again.onTop)
            verify(!(again.flags & Qt.WindowStaysOnTopHint))
            compare(again.width, 400)
            compare(again.height, 225)
            compare(again.x, 40)
            compare(again.y, 30)
        }

        function test_tab_and_backtab_wake_hidden_toolbar() {
            const savedReduceMotion = Appearance.reduceMotion
            Appearance.reduceMotion = true
            try {
                win.requestActivate()
                tryVerify(() => win.active)
                const content = find(win.contentItem, (i) => i.objectName === "cameraContent")
                const toolbar = find(win.contentItem, (i) => i.objectName === "cameraToolbar")
                const wakeTimer = findChild(content, "cameraWakeTimer")
                verify(content && toolbar && wakeTimer)

                // Streaming with wakeTimer stopped and no focused button hides the toolbar.
                wakeTimer.stop()
                tryVerify(() => !content.controlsShown && !toolbar.visible)

                // Tab wakes the toolbar and focuses the first visible button (camera switch).
                const tabEv = { key: Qt.Key_Tab, modifiers: Qt.NoModifier, accepted: false }
                content.handleKey(tabEv)
                verify(tabEv.accepted)
                verify(content.controlsShown && toolbar.visible)
                const switchBtn = button(win, "Use the front camera")
                verify(switchBtn && switchBtn.activeFocus)

                // While the toolbar is shown, Tab is left to Qt's normal focus chain.
                const shownTabEv = { key: Qt.Key_Tab, modifiers: Qt.NoModifier, accepted: false }
                content.handleKey(shownTabEv)
                verify(!shownTabEv.accepted)

                // Hide again with phone screen streaming (switchBtn hidden): Tab skips to turnBtn.
                switchBtn.focus = false
                wakeTimer.stop()
                Webcam.activeSource = "screen"
                tryVerify(() => !content.controlsShown && !toolbar.visible)
                const tabEv2 = { key: Qt.Key_Tab, modifiers: Qt.NoModifier, accepted: false }
                content.handleKey(tabEv2)
                verify(tabEv2.accepted)
                const turnBtn = button(win, "Turn the picture (Ctrl+R)")
                verify(turnBtn && turnBtn.activeFocus)

                // Backtab from hidden focuses the last visible button (Close).
                turnBtn.focus = false
                wakeTimer.stop()
                tryVerify(() => !content.controlsShown && !toolbar.visible)
                const backEv = { key: Qt.Key_Backtab, modifiers: Qt.ShiftModifier, accepted: false }
                content.handleKey(backEv)
                verify(backEv.accepted)
                const closeBtn = button(win, "Close")
                verify(closeBtn && closeBtn.activeFocus)

                // Ctrl+R shortcut still turns the picture.
                const ctrlR = { key: Qt.Key_R, modifiers: Qt.ControlModifier, accepted: false }
                content.handleKey(ctrlR)
                verify(ctrlR.accepted)
                compare(win.turn, 90)
            } finally {
                Webcam.activeSource = "camera"
                Appearance.reduceMotion = savedReduceMotion
            }
        }
    }
}
