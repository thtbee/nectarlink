// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Another PC's screen in its window: waiting for its user, why there's no
// picture, its screens and its sound in the bar, and one notice that never
// lies on the picture.
Item {
    id: root
    width: 200
    height: 200

    Component {
        id: windowComponent
        PcScreenWindow { mirrorKey: "pc/0" }
    }

    TestCase {
        name: "PcScreenWindow"
        when: windowShown

        property var win: null
        property string before: ""

        function initTestCase() { before = Mirror.windows }
        function cleanupTestCase() { Mirror.windows = before }

        function init() {
            Mirror.pcCalls = []
            Prompts.calls = []
            Prompts.pcMirrorActive = false
            say({ phase: "asking" })
            win = createTemporaryObject(windowComponent, root)
            verify(win, "PcScreenWindow loads with the stubs")
        }

        // What the app says of the window: `info`, and of the PC in it.
        function say(info, pc) {
            Mirror.windows = JSON.stringify([Object.assign({
                key: "pc/0", monitorScreen: "", device: "pc", session: 0, name: "Studio", phase: "showing", online: true, app: false,
                savedX: null, savedY: null, savedWidth: 0, savedHeight: 0,
                pc: Object.assign({ why: "", away: "", sound: false, screens: [], monitor: false }, pc || {})
            }, info || {})])
        }
        function part(name) { return findChild(win.contentItem, name) }
        function show(pc) {
            say({}, pc)
            part("pcScreenVideo").frameSize = Qt.size(1920, 1088)
            tryVerify(() => win.sized)
            // What's in the window follows its new size with the next events.
            tryVerify(() => win.contentItem.width === win.width && win.contentItem.height === win.height)
        }
        function button(item, label) {
            if (item.label === label && item.clicked !== undefined)
                return item
            for (let i = 0; i < item.children.length; i++) {
                const found = button(item.children[i], label)
                if (found)
                    return found
            }
            return null
        }

        function test_it_waits_for_the_other_pcs_user() {
            verify(part("pcScreenStatus").visible)
            verify(!part("pcScreenStrip").visible)
            compare(part("pcScreenStatusTitle").text, "Allow it on Studio")
            compare(part("pcScreenStatusText").text, "Studio asks whether this PC may see its screen.")
            verify(!part("pcScreenAgain").visible)
            part("pcScreenCancel").clicked()
            compare(Mirror.pcCalls, ["stop|pc/0"])
        }

        function test_a_locked_pc_is_not_said_to_ask() {
            say({ phase: "asking" }, { away: "locked" })
            compare(part("pcScreenStatusTitle").text, "Starting…")
            compare(part("pcScreenStatusText").text, "Studio is locked. Unlock it there to go on.")
            say({ phase: "asking" }, { away: "secure" })
            compare(part("pcScreenStatusText").text, "Windows is asking for permission on Studio. Answer it there to go on.")
            say({ phase: "asking" }, {})
            compare(part("pcScreenStatusTitle").text, "Allow it on Studio")
        }

        function test_it_says_why_there_is_no_picture_data() {
            return [
                { tag: "a no", why: "refused", reason: "", title: "Not allowed on Studio", text: "You can ask again in a minute." },
                { tag: "the other way round", why: "views_this_pc", reason: "", title: "Studio is looking at this PC",
                  text: "Stop that first, then you can see its screen." },
                { tag: "stopped there", why: "", reason: "", title: "Studio's screen has stopped", text: "" },
                { tag: "a reason", why: "", reason: "The connection to Studio was lost.", title: "Studio's screen has stopped",
                  text: "The connection to Studio was lost." }
            ]
        }
        function test_it_says_why_there_is_no_picture(data) {
            say({ phase: "ended", reason: data.reason }, { why: data.why })
            compare(part("pcScreenStatusTitle").text, data.title)
            compare(part("pcScreenStatusText").text, data.text)
            verify(part("pcScreenAgain").visible)
            part("pcScreenAgain").clicked()
            compare(Mirror.pcCalls, ["reopen|pc/0"])
        }

        function test_the_other_pcs_view_is_stopped_first() {
            Prompts.pcMirrorActive = true
            say({ phase: "ended" }, { why: "views_this_pc" })
            verify(!part("pcScreenAgain").visible)
            part("pcScreenStopSharing").clicked()
            compare(Prompts.calls, ["stopPcMirror"])
            verify(part("pcScreenAgain").visible, "now it can be tried again")
        }

        function test_the_bar_is_above_the_picture_not_on_it() {
            show()
            verify(!part("pcScreenStatus").visible)
            const strip = part("pcScreenStrip")
            const video = part("pcScreenVideo")
            verify(strip.visible)
            compare(strip.y + strip.height, video.y)
            // The window has the picture's shape.
            verify(Math.abs(video.width / video.height - 1920 / 1088) < 0.02, video.width + "x" + video.height)
        }

        function test_a_wide_screen_after_an_upright_one_is_not_tiny() {
            show()
            const video = part("pcScreenVideo")
            video.frameSize = Qt.size(1080, 1920)
            tryVerify(() => video.height > video.width)
            const area = video.width * video.height
            video.frameSize = Qt.size(1920, 1080)
            tryVerify(() => Math.abs(video.width / video.height - 1920 / 1080) < 0.02)
            verify(video.width * video.height > area * 0.7, video.width + "x" + video.height)
        }

        function test_screens_are_offered_only_when_there_are_several() {
            show()
            verify(!part("pcScreenPicker").visible)
            show({ screens: [{ id: 7, shown: true, number: 1, name: "" }, { id: 9, shown: false, number: 2, name: "" }] })
            verify(part("pcScreenPicker").visible)
            const second = findChild(part("pcScreenStrip"), "pcScreen2")
            verify(!second.Accessible.checked)
            // Laid out beside the first, not still under it.
            tryCompare(second, "x", 32)
            tryCompare(part("pcScreenPicker"), "width", 68)
            mouseClick(second)
            compare(Mirror.pcCalls, ["screen|pc/0|9"])
        }

        function test_a_screen_has_the_number_and_name_of_its_pcs_settings() {
            show({ screens: [{ id: 7, shown: false, number: 1, name: "DELL" }, { id: 9, shown: true, number: 4, name: "VDD by MTT" }] })
            const strip = part("pcScreenStrip")
            const fourth = findChild(strip, "pcScreen4")
            verify(fourth)
            compare(fourth.Accessible.name, "Screen 4, VDD by MTT")
            verify(!findChild(strip, "pcScreen2"))
            compare(findChild(strip, "pcScreenMonitorName").text, "VDD by MTT")
            show({ screens: [{ id: 7, shown: true, number: 1, name: "" }, { id: 9, shown: false, number: 2, name: "" }] })
            verify(!findChild(strip, "pcScreenMonitorName").visible)
        }

        function test_a_monitor_that_lost_its_connection_waits_in_full_screen_and_comes_back() {
            show({ monitor: true })
            tryVerify(() => win.fullscreen)
            say({ phase: "asking" }, { monitor: true, returning: true })
            part("pcScreenVideo").frameSize = Qt.size(0, 0)
            verify(part("pcScreenStatus").visible)
            compare(part("pcScreenStatusTitle").text, "Waiting for Studio")
            compare(part("pcScreenStatusText").text, "The connection was lost. The monitor comes back by itself.")
            verify(part("pcScreenCancel").visible)
            verify(win.fullscreen)
            // For hours maybe: nothing is drawn again and again.
            const spinner = part("pcScreenStatusSpinner")
            verify(!spinner.visible)
            say({ phase: "asking" }, { monitor: true, away: "locked" })
            verify(!spinner.visible)
            say({ phase: "asking" }, { monitor: true })
            verify(spinner.visible, "its user is asked")
            // A phone looks at that PC meanwhile.
            say({ phase: "asking" }, { monitor: true, returning: true, inUse: true })
            compare(part("pcScreenStatusTitle").text, "Waiting for Studio")
            compare(part("pcScreenStatusText").text, "Another device is looking at it now. The monitor comes back by itself.")
            show({ monitor: true })
            verify(!part("pcScreenStatus").visible)
            verify(win.fullscreen)
            say({ phase: "ended" }, { monitor: true, why: "ask_again" })
            compare(part("pcScreenStatusText").text,
                    "Try again asks on Studio. Choose Allow for this device there, and it comes back by itself next time.")
            verify(part("pcScreenAgain").visible)
        }

        function test_a_missing_monitor_is_said_and_no_other_is_shown_for_it() {
            show({ monitor: true })
            tryVerify(() => win.fullscreen)
            const screens = [{ id: 11, shown: false, number: 1, name: "DELL" }, { id: 12, shown: false, number: 2, name: "" }]
            // Its picture comes, but it's of another screen.
            say({}, { monitor: true, covered: true, missing: true, screens: screens })
            verify(!win.showing)
            const status = part("pcScreenStatus")
            verify(status.visible)
            compare(Qt.size(status.width, status.height), Qt.size(win.contentItem.width, win.contentItem.height), "over all of it")
            compare(part("pcScreenStatusTitle").text, "The monitor isn't there")
            verify(part("pcScreenCancel").visible)
            compare(part("pcScreenInstead1").text, "Screen 1 · DELL")
            part("pcScreenInstead2").clicked()
            compare(Mirror.pcCalls[Mirror.pcCalls.length - 1], "screen|pc/0|12")
            // Without a picture, as when it was opened by hand.
            say({ phase: "asking" }, { monitor: true, returning: true, missing: true, screens: screens })
            compare(part("pcScreenStatusTitle").text, "The monitor isn't there")
            say({ phase: "asking" }, { monitor: true, returning: true })
            compare(part("pcScreenStatusTitle").text, "Waiting for Studio")
            verify(!part("pcScreenInstead1"))
            // The right one, once it's sure.
            say({}, { monitor: true, covered: true })
            compare(part("pcScreenStatusTitle").text, "Starting…")
            show({ monitor: true })
            verify(!status.visible)
        }

        function test_its_sound_is_off_until_asked_for() {
            show()
            button(part("pcScreenStrip"), "Play its sound here").clicked()
            compare(Mirror.pcCalls, ["sound|pc/0"])
            show({ sound: true })
            verify(button(part("pcScreenStrip"), "Stop playing its sound here"))
        }

        function test_its_lock_screen_dims_the_picture_and_says_so_in_the_bar() {
            show()
            verify(!part("pcScreenNotice").visible)
            show({ away: "locked" })
            verify(!part("pcScreenDark").visible, "only a monitor goes black")
            const notice = part("pcScreenNotice")
            tryVerify(() => notice.visible)
            compare(notice.Accessible.name, "Studio is locked. Unlock it there to go on.")
            const strip = part("pcScreenStrip")
            verify(notice.y >= 0 && notice.y + notice.height <= strip.height)
            tryVerify(() => part("pcScreenVideo").opacity < 0.5)
            show({ away: "secure" })
            compare(notice.Accessible.name, "Windows is asking for permission on Studio. Answer it there to go on.")
            show()
            verify(!notice.visible)
            tryCompare(part("pcScreenVideo"), "opacity", 1)
        }

        function test_use_as_a_monitor_fills_the_screen_and_says_its_size() {
            show()
            const row = part("pcScreenMonitor")
            verify(!row.checked)
            row.triggered()
            const size = Screen.width * Screen.devicePixelRatio + "x" + Screen.height * Screen.devicePixelRatio
            compare(Mirror.pcCalls, ["monitor|pc/0|" + size])
            verify(!win.fullscreen, "only once the app has taken it")

            say({}, { monitor: true })
            tryVerify(() => win.fullscreen)
            verify(row.checked)
            tryVerify(() => Mirror.pcCalls.length === 2)
            compare(Mirror.pcCalls[1], "monitor|pc/0|" + size, "the monitor it fills now")

            // Esc: a window, and it stays one though more is heard of the PC.
            win.toggleFullscreen()
            tryVerify(() => !win.fullscreen)
            say({}, { monitor: true, sound: true })
            wait(50)
            verify(!win.fullscreen)

            row.triggered()
            compare(Mirror.pcCalls[Mirror.pcCalls.length - 1], "window|pc/0")
        }

        function test_a_monitor_opens_in_full_screen_with_its_first_picture() {
            say({ phase: "asking" }, { monitor: true })
            wait(50)
            verify(!win.fullscreen, "while its user is asked, it's a window")
            show({ monitor: true })
            tryVerify(() => win.fullscreen)
        }

        function test_a_monitor_that_only_copies_says_so_until_closed() {
            show({ monitor: true })
            const hint = part("pcScreenCopyHint")
            verify(!hint.visible)
            say({}, { monitor: true, copyHint: true })
            verify(hint.visible)
            verify(findChild(hint, "pcScreenCopyHintLink").visible)
            findChild(hint, "pcScreenCopyHintClose").clicked()
            compare(Mirror.pcCalls[Mirror.pcCalls.length - 1], "copyHint|pc/0")
            say({}, { monitor: true, copyHint: true, away: "locked" })
            verify(!hint.visible, "a locked monitor is black")
        }

        function test_a_monitor_says_how_to_leave_full_screen() {
            show({ monitor: true })
            tryVerify(() => win.fullscreen)
            compare(win.notice, "Esc leaves full screen")
            const notice = part("pcScreenFullscreenNotice")
            verify(notice.visible)
            // Above the hint, not on it.
            say({}, { monitor: true, copyHint: true })
            const hint = part("pcScreenCopyHint")
            tryVerify(() => notice.y + notice.height <= hint.y, 1000, notice.y + " " + hint.y)
            win.toggleFullscreen()
            tryVerify(() => !win.fullscreen)
            compare(win.notice, "", "it's left")
        }

        function test_a_monitor_whose_pc_is_locked_when_it_comes_back_is_black() {
            show({ monitor: true })
            tryVerify(() => win.fullscreen)
            part("pcScreenVideo").frameSize = Qt.size(0, 0)
            say({ phase: "asking" }, { monitor: true, away: "locked" })
            verify(part("pcScreenDark").visible)
            compare(win.notice, "Studio is locked. Unlock it there to go on.")
        }

        function test_the_screen_stays_on_only_while_a_monitor_shows_a_picture() {
            Mirror.screenOn = false
            show()
            win.toggleFullscreen()
            tryVerify(() => win.fullscreen)
            verify(!Mirror.screenOn, "a window in full screen isn't a monitor")
            say({}, { monitor: true })
            verify(Mirror.screenOn)
            say({}, { monitor: true, away: "locked" })
            verify(!Mirror.screenOn, "its PC is locked")
            say({}, { monitor: true, away: "secure" })
            verify(!Mirror.screenOn, "nobody may be there to answer it")
            say({}, { monitor: true })
            verify(Mirror.screenOn)
            say({}, { monitor: true, covered: true })
            verify(!Mirror.screenOn, "there's no picture to look at")
            say({ phase: "asking" }, { monitor: true, returning: true })
            verify(!Mirror.screenOn, "the connection is gone")
            say({}, { monitor: true })
            verify(Mirror.screenOn)
            win.toggleFullscreen()
            tryVerify(() => !win.fullscreen)
            verify(!Mirror.screenOn)
        }

        function test_a_monitor_goes_black_at_once_when_its_pc_locks() {
            show({ monitor: true })
            const dark = part("pcScreenDark")
            verify(!dark.visible)
            say({}, { monitor: true, away: "locked" })
            verify(dark.visible)
            compare(Qt.size(dark.width, dark.height), Qt.size(part("pcScreenVideo").width, part("pcScreenVideo").height))
            say({}, { monitor: true })
            verify(!dark.visible)
            // Windows asking for permission isn't a lock: its user is there.
            say({}, { monitor: true, away: "secure" })
            verify(!dark.visible)
            tryVerify(() => Math.abs(part("pcScreenVideo").opacity - 0.35) < 0.01)
        }

        function test_more_opens_under_its_button_and_closes_with_escape() {
            show()
            const menu = part("pcScreenMenu")
            findChild(part("pcScreenStrip"), "pcScreenMore").clicked()
            verify(menu.opened)
            menu.close()
            verify(!menu.opened)
        }
    }
}
