// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// QML's unused memory is freed while nothing moves: not during a scroll or an
// animation, but soon after, once, and then nothing runs. The window's real
// frames say what moves, as in the app without the animation pacer
// (cpp/stillness.cpp).
Item {
    id: root
    width: 400
    height: 400

    property double lastFrame: 0
    property int frames: 0
    property bool mouseDown: false

    Connections {
        target: root.Window.window
        function onFrameSwapped() {
            root.lastFrame = Date.now()
            root.frames++
        }
    }

    ListView {
        id: list
        anchors.fill: parent
        model: 2000
        delegate: Rectangle {
            required property int index
            width: list.width
            height: 40
            color: index % 2 ? "#ffffff" : "#dddddd"
        }
    }
    Rectangle {
        id: box
        width: 20
        height: 20
        color: "#808080"
        NumberAnimation on x {
            id: slide
            running: false
            from: 0
            to: 300
            duration: 1000
        }
    }

    QuietCollect {
        id: quiet
        needed: true
        delay: 200
        stillFor: 100
        stillMs: () => {
            root.asked++
            return root.mouseDown ? 0 : Date.now() - root.lastFrame
        }
        collect: () => {
            root.collected++
            root.moving = root.moving || list.moving || slide.running
        }
    }
    property int asked: 0
    property int collected: 0
    // Whether it was ever done in the middle of a movement.
    property bool moving: false

    TestCase {
        name: "QuietCollect"
        when: windowShown

        function init() {
            quiet.stop()
            quiet.needed = true
            quiet.patience = 60000
            list.cancelFlick()
            list.contentY = 0
            root.mouseDown = false
            wait(150)
            root.asked = 0
            root.collected = 0
            root.moving = false
            root.frames = 0
        }

        function test_waits_for_a_scroll_to_end() {
            list.flick(0, -3000)
            verify(list.moving)
            quiet.request()
            wait(500)
            verify(list.moving, "still scrolling")
            verify(root.frames > 5, "the scroll draws")
            verify(root.asked > 2, "it looked")
            compare(root.collected, 0, "not during the scroll")
            tryCompare(root, "collected", 1, 10000, "but after it")
            verify(!root.moving)
        }

        function test_waits_for_an_animation_to_end() {
            slide.restart()
            quiet.request()
            wait(600)
            verify(slide.running)
            verify(root.asked > 1, "it looked")
            compare(root.collected, 0, "not during the animation")
            tryCompare(root, "collected", 1, 5000, "but after it")
            verify(!root.moving)
        }

        function test_waits_for_the_mouse_button() {
            root.mouseDown = true
            quiet.request()
            wait(700)
            compare(root.collected, 0, "not while a button is down")
            root.mouseDown = false
            tryCompare(root, "collected", 1, 2000)
        }

        // An app that's left alone, minimized or hidden draws nothing.
        function test_an_idle_app_is_woken_once() {
            quiet.request()
            quiet.request()
            quiet.request()
            tryCompare(root, "collected", 1, 2000)
            const asked = root.asked
            verify(!quiet.running)
            wait(700)
            compare(root.collected, 1, "several requests are one")
            compare(root.asked, asked, "and nothing asks any more")
        }

        // Something that never stops moving, such as a video.
        function test_gives_up_at_some_point() {
            quiet.patience = 700
            root.mouseDown = true
            quiet.request()
            tryCompare(quiet, "running", false, 3000)
            verify(root.asked > 2 && root.asked < 10, "a few looks, not a busy loop: " + root.asked)
            compare(root.collected, 0)
        }

        function test_does_nothing_where_its_not_needed() {
            quiet.needed = false
            quiet.request()
            verify(!quiet.running)
            compare(root.asked, 0)
        }
    }
}
