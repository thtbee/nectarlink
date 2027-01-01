// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Videos in the Photos viewer (#1716): they start in place, the arrow keys
// move in one that's started, and nothing plays on out of sight.
Item {
    id: root
    width: 1000
    height: 700

    PhotosPage {
        id: page
        anchors.fill: parent
        active: true
        deviceId: "phone"
        deviceName: "Pixel"
    }

    TestCase {
        name: "PhotosVideo"
        when: windowShown

        function init() {
            VideoPlayer.reset()
            Photos.fill(3)
            // The one in the middle is a video.
            Photos.setProperty(1, "isVideo", true)
            Photos.setProperty(1, "duration", 60000)
            Photos.revision++
            Photos.saving = false
            page.active = true
            page.viewerIndex = -1
            page.videoFullscreen = false
            PhoneFiles.section = "photos"
        }
        function cleanup() {
            page.viewerIndex = -1
        }

        function play() {
            page.openViewer(1)
            page.playViewed()
            verify(page.videoStarted)
            const video = findChild(page, "stageVideo").item
            verify(video !== null)
            tryCompare(video, "activeFocus", true)
            return video
        }

        function test_it_starts_in_place() {
            page.openViewer(1)
            const button = findChild(page, "viewerPlay")
            tryCompare(button, "visible", true)
            button.clicked()
            compare(VideoPlayer.asked, ["open p1"])
            verify(page.videoStarted)
            verify(!button.visible, "the bar in the picture has the button now")
        }

        function test_what_cant_play_here_opens_in_the_default_player() {
            VideoPlayer.plays = false
            Photos.opened = []
            page.openViewer(1)
            page.playViewed()
            compare(Photos.opened, ["p1"])
            verify(!page.videoStarted)
        }

        function test_the_arrow_keys_move_in_a_started_video_only() {
            page.openViewer(1)
            page.forceActiveFocus()
            keyClick(Qt.Key_Right)
            compare(page.viewerId, "p2", "not started: the next one")
            keyClick(Qt.Key_Left)
            compare(page.viewerId, "p1")

            play()
            keyClick(Qt.Key_Right)
            compare(page.viewerId, "p1")
            compare(VideoPlayer.position, 5000)
            // Paused as well.
            keyClick(Qt.Key_Space)
            compare(VideoPlayer.phase, "paused")
            keyClick(Qt.Key_Right)
            compare(VideoPlayer.position, 10000)
            keyClick(Qt.Key_Left)
            keyClick(Qt.Key_Left)
            keyClick(Qt.Key_Left)
            compare(VideoPlayer.position, 0, "never before the start")

            keyClick(Qt.Key_PageDown)
            compare(page.viewerId, "p2")
            compare(VideoPlayer.item, "", "going on closes it")
            keyClick(Qt.Key_PageUp)
            compare(page.viewerId, "p1")
            verify(!page.videoStarted, "it doesn't start by itself")
        }

        // As the buttons beside the photo, which are mirrored.
        function test_the_arrow_keys_follow_the_photos_right_to_left() {
            root.LayoutMirroring.enabled = true
            root.LayoutMirroring.childrenInherit = true
            try {
                page.openViewer(0)
                page.forceActiveFocus()
                const first = page.viewerId
                keyClick(Qt.Key_Right)
                compare(page.viewerId, first, "none before the first")
                keyClick(Qt.Key_Left)
                verify(page.viewerId !== first, "the next one is on the left")
                keyClick(Qt.Key_Right)
                compare(page.viewerId, first)
            } finally {
                root.LayoutMirroring.enabled = false
            }
        }

        function test_time_runs_left_to_right_in_every_language() {
            const video = play()
            const bar = findChild(video, "videoControls")
            const start = findChild(video, "videoPlay"), end = findChild(video, "videoFullscreen")
            root.LayoutMirroring.enabled = true
            root.LayoutMirroring.childrenInherit = true
            verify(start.x < end.x)
            keyClick(Qt.Key_Right)
            compare(VideoPlayer.position, 5000)
            root.LayoutMirroring.enabled = false
            verify(bar.visible)
        }

        function test_the_time_bar_is_dragged() {
            const video = play()
            const seek = findChild(video, "videoSeek")
            mousePress(seek, 4, seek.height / 2)
            mouseMove(seek, seek.width / 2, seek.height / 2)
            compare(VideoPlayer.position, 0, "not before it's let go")
            verify(["0:29", "0:30", "0:31"].indexOf(findChild(video, "videoElapsed").text) >= 0)
            mouseRelease(seek, seek.width / 2, seek.height / 2)
            fuzzyCompare(VideoPlayer.position, 30000, 500)
        }

        function test_sound() {
            const video = play()
            const mute = findChild(video, "videoMute"), slider = findChild(video, "videoVolume")
            mute.clicked()
            verify(VideoPlayer.muted)
            compare(slider.value, 0)
            mute.clicked()
            verify(!VideoPlayer.muted)
            // Its own arrow keys change it, not the place in the video.
            slider.forceActiveFocus()
            keyClick(Qt.Key_Left)
            fuzzyCompare(VideoPlayer.volume, 0.95, 0.001)
            compare(VideoPlayer.position, 0)
            VideoPlayer.hasSound = false
            verify(!mute.enabled && !slider.enabled)
        }

        function test_a_sideways_video_is_turned() {
            const video = play()
            const picture = findChild(video, "videoPicture")
            compare(picture.width, video.width)
            VideoPlayer.turns = 1
            compare(picture.rotation, 90)
            compare(picture.width, video.height)
            compare(picture.height, video.width)
        }

        function test_the_bar_goes_while_it_plays_and_stays_while_paused() {
            const video = play()
            video.idleAfterMs = 50
            video.wake()
            mouseMove(root, 1, 1)
            tryCompare(video, "controlsShown", false)
            video.wake()
            verify(video.controlsShown)
            keyClick(Qt.Key_Space)
            wait(120)
            verify(video.controlsShown, "paused, it stays")
        }

        function test_what_went_wrong_is_said_with_a_way_on() {
            const video = play()
            const text = findChild(video, "videoProblemText")
            const retry = findChild(video, "videoRetry"), other = findChild(video, "videoElsewhere")
            const seen = {}
            for (const problem of ["offline", "network", "away", "denied", "busy", "missing", "changed", "unread", "card", "decoder", "hevc", "format"]) {
                VideoPlayer.phase = "failed"
                VideoPlayer.problem = problem
                verify(text.text.length > 0 && !seen[text.text], problem)
                seen[text.text] = true
                verify(!(retry.visible && other.visible))
                compare(problem === "missing", !retry.visible && !other.visible, problem)
                compare(["offline", "network", "away", "denied", "busy", "changed", "unread", "card"].indexOf(problem) >= 0, retry.visible, problem)
            }
            VideoPlayer.problem = "offline"
            VideoPlayer.asked = []
            retry.clicked()
            compare(VideoPlayer.asked, ["toggle"])

            VideoPlayer.phase = "failed"
            VideoPlayer.problem = "format"
            Photos.opened = []
            other.clicked()
            compare(Photos.opened, ["p1"])
        }

        function test_nothing_plays_on_out_of_sight() {
            play()
            page.active = false
            compare(VideoPlayer.phase, "paused", "another page is in front")
            page.active = true
            compare(VideoPlayer.phase, "paused", "it waits for the user")
            page.viewerIndex = -1
            compare(VideoPlayer.item, "")
        }

        function test_more_opens_the_default_player_and_pauses() {
            play()
            page.showViewerMenu(findChild(page, "viewerMore"))
            const menu = findChild(page, "photosContextMenu")
            tryCompare(menu, "opened", true)
            compare(menu.entries.filter(e => !e.separator).map(e => e.key), ["open", "saveToFolder", "move"])
            Photos.opened = []
            menu.chosen("open")
            menu.close()
            compare(Photos.opened, ["p1"])
            compare(VideoPlayer.phase, "paused")
        }

        function test_full_screen_and_back() {
            const video = play()
            findChild(video, "videoFullscreen").clicked()
            verify(page.videoFullscreen)
            compare(findChild(page, "stageVideo").item, null, "one picture at a time")
            page.videoFullscreen = false
            verify(findChild(page, "stageVideo").item !== null)
            verify(page.videoStarted)
            // That window takes the keys until it's really gone.
            wait(50)
            tryCompare(root.Window.window, "active", true)
            tryCompare(findChild(page, "stageVideo").item, "activeFocus", true)
            keyClick(Qt.Key_Right)
            compare(VideoPlayer.position, 5000, "the keys work here again")
            // Closed while in full screen: that window goes too.
            page.videoFullscreen = true
            page.viewerIndex = -1
            verify(!page.videoFullscreen)
            tryCompare(root.Window.window, "active", true)
        }

        function test_another_page_in_front_ends_full_screen() {
            play()
            page.videoFullscreen = true
            page.active = false
            verify(!page.videoFullscreen)
            compare(VideoPlayer.phase, "paused")
            page.active = true
            verify(!page.videoFullscreen, "back in Photos it's in the viewer")
            verify(page.videoStarted)
        }
    }
}
