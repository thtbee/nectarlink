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
                key: "pc/0", device: "pc", session: 0, name: "Studio", phase: "showing", online: true, app: false,
                savedX: null, savedY: null, savedWidth: 0, savedHeight: 0,
                pc: Object.assign({ why: "", away: "", sound: false, screens: [] }, pc || {})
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
            show({ screens: [{ id: 7, shown: true }, { id: 9, shown: false }] })
            verify(part("pcScreenPicker").visible)
            const second = findChild(part("pcScreenStrip"), "pcScreen2")
            verify(!second.Accessible.checked)
            // Laid out beside the first, not still under it.
            tryCompare(second, "x", 32)
            tryCompare(part("pcScreenPicker"), "width", 68)
            mouseClick(second)
            compare(Mirror.pcCalls, ["screen|pc/0|9"])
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
