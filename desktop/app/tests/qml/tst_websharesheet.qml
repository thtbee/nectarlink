// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Share by QR code (#1229): the sheet asks what to share (files, a folder
// or text, #1351), shows the link while it works, can't be clicked away
// mid-share, and stops the share when it closes.
Item {
    id: root
    width: 900
    height: 800

    WebShareSheet { id: sheet }

    function liveState(extra) {
        const s = {
            state: "live", problem: "", url: "http://192.168.1.20:5000/abc/",
            urls: ["http://192.168.1.20:5000/abc/", "http://10.0.0.4:5000/abc/"], address: 0,
            qrPath: "M0 0h1v1h-1z", qrSize: 21, expiresAt: Date.now() + 9.5 * 60000, ended: "",
            accepts: true, receiveDir: "C:/Users/me/Downloads/Nectarlink",
            files: [
                { id: 1, name: "notes.pdf", size: 2048, kind: "file", count: 0 },
                { id: 2, name: "Trip.zip", size: 4096, kind: "folder", count: 3 },
                { id: 3, name: "Door code", size: 14, kind: "text", count: 0 }
            ],
            activity: [
                { id: "7", way: "in", name: "photo.jpg", peer: "192.168.1.9", done: 10, total: 10, state: "done", saved: true },
                { id: "6", way: "out", name: "notes.pdf", peer: "192.168.1.9", done: 1024, total: 2048, state: "running", saved: false }
            ]
        }
        for (const k in extra) s[k] = extra[k]
        return JSON.stringify(s)
    }

    TestCase {
        name: "WebShareSheet"
        when: windowShown

        function init() {
            WebShare.state = JSON.stringify({ state: "idle", problem: "" })
            WebShare.calls = []
            AppController.copied = ""
            Diagnostics.doctorRuns = 0
        }
        function cleanup() {
            WebShare.state = JSON.stringify({ state: "idle", problem: "" })
            sheet.close()
        }
        // Clicks a part of the sheet once it has laid out: a new state moves
        // the parts in the card on the next frame, and a click aimed before
        // that lands where the part was.
        function click(name) {
            const item = findChild(sheet, name)
            verify(item && item.visible, name + " shows")
            waitForRendering(sheet, 500)
            mouseClick(item)
        }
        function shown(name) {
            const item = findChild(sheet, name)
            return item && item.visible
        }

        function test_before_a_link_it_asks_what_to_share() {
            sheet.open()
            verify(shown("webShareIntro"))
            verify(!shown("webShareLink"))
            verify(shown("webShareChoose"))
            verify(shown("webShareChooseFolder"))
            verify(shown("webShareWriteText"))
            verify(!shown("webShareComposer"))
            verify(!shown("webShareProblem"))
        }

        function test_text_written_starts_a_share_with_it() {
            sheet.open()
            click("webShareWriteText")
            verify(shown("webShareComposer"))
            verify(!shown("webShareChoose"), "the choices step aside while writing")
            const share = findChild(sheet, "webShareShareText")
            verify(!share.enabled, "nothing to share yet")
            findChild(sheet, "webShareTextBox").text = "Door code 1234"
            verify(share.enabled)
            compare(share.text, "Share text")
            click("webShareShareText")
            compare(WebShare.calls, ["start:0:1:false"])
            verify(!shown("webShareComposer"))
            compare(findChild(sheet, "webShareTextBox").text, "")
        }

        function test_each_thing_that_is_shared_has_a_row() {
            WebShare.state = root.liveState({})
            sheet.open()
            for (const id of [1, 2, 3])
                verify(shown("webShareFile:" + id), "row " + id)
        }

        function test_a_live_share_takes_more_text_and_folders() {
            sheet.open()
            WebShare.state = root.liveState({})
            verify(shown("webShareAddFolder"))
            click("webShareAddText")
            verify(shown("webShareComposer"))
            findChild(sheet, "webShareTextBox").text = "hello"
            compare(findChild(sheet, "webShareShareText").text, "Add text")
            click("webShareShareText")
            compare(WebShare.calls, ["text:hello"])
            verify(!shown("webShareComposer"))
        }

        function test_writing_ends_when_the_sheet_closes() {
            sheet.open()
            click("webShareWriteText")
            findChild(sheet, "webShareTextBox").text = "draft"
            sheet.close()
            sheet.open()
            verify(!sheet.writing)
            compare(findChild(sheet, "webShareTextBox").text, "")
        }

        function test_what_isnt_shared_is_said() {
            sheet.open()
            WebShare.state = root.liveState({})
            verify(!shown("webShareRejected"))
            WebShare.state = root.liveState({ rejected: [{ name: "Everything", why: "tooMany" }, { name: "locked.db", why: "unreadable" }] })
            verify(shown("webShareRejected"))
            const text = findChild(sheet, "webShareRejected").text
            const limit = Qt.locale().toString(100000, "f", 0)
            verify(text.indexOf("Everything isn't shared") >= 0 && text.indexOf(limit) >= 0, text)
            verify(text.indexOf("locked.db isn't shared: it can't be read.") >= 0, text)
        }

        function test_text_stops_at_what_the_page_takes_and_says_so() {
            compare(sheet.utf8Bytes("aé€😀"), 1 + 2 + 3 + 4)
            compare(sheet.utf8Cut("aé€😀", 6), 3, "the euro sign fits, the emoji doesn't")
            compare(sheet.utf8Cut("😀😀", 5), 2, "a pair isn't split")
            sheet.open()
            click("webShareWriteText")
            const box = findChild(sheet, "webShareTextBox")
            verify(!shown("webShareTextFull"))
            // Chinese takes 3 bytes a character: 64 KB is 21,845 of them.
            box.text = "字".repeat(30000)
            compare(box.text.length, 21845)
            verify(sheet.utf8Bytes(box.text) <= sheet.maxTextBytes)
            verify(shown("webShareTextFull"), "it says it's full")
            box.text = "short"
            verify(!shown("webShareTextFull"))
        }

        function test_rows_say_what_each_item_is() {
            compare(sheet.itemText({ kind: "file", size: 2048 }), "2 KB")
            compare(sheet.itemText({ kind: "folder", count: 3, size: 2048 }), "3 files · 2 KB")
            compare(sheet.itemText({ kind: "text", size: 12 }), "Text")
            compare(sheet.itemIcon("folder"), Icons.folder)
            compare(sheet.itemIcon("text"), Icons.text)
            compare(sheet.itemIcon("file"), Icons.file)
        }

        function test_receiving_is_off_until_turned_on_each_time() {
            sheet.open()
            compare(sheet.receive, false)
            verify(!shown("webShareReceiveOnly"))
            verify(!findChild(sheet, "webShareReceive").checked)
            sheet.receive = true
            sheet.close()
            sheet.open()
            compare(sheet.receive, false, "a new share starts with receiving off again")
        }

        function test_only_receive_starts_without_files_and_needs_receiving_on() {
            sheet.open()
            sheet.receive = true
            click("webShareReceiveOnly")
            compare(WebShare.calls, ["start:0:0:true"])
            sheet.receive = false
            verify(!shown("webShareReceiveOnly"))
        }

        function test_a_network_that_keeps_devices_out_points_to_the_doctor() {
            sheet.open()
            WebShare.state = root.liveState({})
            verify(!shown("webShareKeptOut"))
            WebShare.state = root.liveState({ keptOut: true })
            verify(shown("webShareKeptOut"))
            click("webShareDoctor")
            compare(Diagnostics.doctorRuns, 1)
            WebShare.state = root.liveState({ state: "ended", ended: "expired", keptOut: true })
            verify(!shown("webShareKeptOut"), "not once the link has ended")
        }

        function test_no_network_says_so() {
            sheet.open()
            WebShare.state = JSON.stringify({ state: "failed", problem: "noNetwork" })
            verify(shown("webShareProblem"))
            verify(findChild(sheet, "webShareProblem").text.indexOf("network") >= 0)
        }

        function test_a_live_link_shows_its_code_and_cant_be_clicked_away() {
            sheet.open()
            WebShare.state = root.liveState({})
            verify(shown("webShareLink"))
            verify(!shown("webShareIntro"))
            compare(findChild(sheet, "webShareUrl").text, "http://192.168.1.20:5000/abc/")
            compare(findChild(sheet, "webShareTimeLeft").text, "Ends in 10 min")
            verify(!sheet.dismissable)
            mouseClick(sheet, 5, 5)
            verify(sheet.opened, "a click outside doesn't end the share")
            compare(WebShare.calls, [])
        }

        function test_copy_more_time_and_another_address() {
            sheet.open()
            WebShare.state = root.liveState({})
            click("webShareCopy")
            compare(AppController.copied, "http://192.168.1.20:5000/abc/")
            click("webShareMoreTime")
            click("webShareOtherAddress")
            compare(WebShare.calls, ["extend", "address:1"])
        }

        function test_one_address_offers_no_other() {
            sheet.open()
            WebShare.state = root.liveState({ urls: ["http://192.168.1.20:5000/abc/"] })
            verify(!shown("webShareOtherAddress"))
        }

        function test_a_transfer_row_stays_while_another_moves() {
            sheet.open()
            WebShare.state = root.liveState({})
            const done = findChild(sheet, "webShareTransfer:7")
            const running = findChild(sheet, "webShareTransfer:6")
            verify(done && running)
            compare(running.transfer.done, 1024)
            const activity = JSON.parse(root.liveState({})).activity
            activity[1].done = 1536
            activity.unshift({ id: "8", way: "in", name: "new.jpg", peer: "192.168.1.9", done: 0, total: 5, state: "running", saved: false })
            WebShare.state = root.liveState({ activity: activity })
            verify(findChild(sheet, "webShareTransfer:8"))
            verify(findChild(sheet, "webShareTransfer:7") === done, "the same row")
            verify(findChild(sheet, "webShareTransfer:6") === running, "the same row")
            compare(running.transfer.done, 1536)
        }

        function test_nothing_shared_says_what_the_other_device_can_do() {
            sheet.open()
            WebShare.state = root.liveState({})
            verify(!shown("webShareNoFiles"))
            WebShare.state = root.liveState({ files: [] })
            verify(shown("webShareNoFiles"))
            verify(findChild(sheet, "webShareNoFiles").text.indexOf("can still send") >= 0)
            WebShare.state = root.liveState({ files: [], accepts: false })
            verify(shown("webShareNoFiles"))
            verify(findChild(sheet, "webShareNoFiles").text.indexOf("can still send") < 0)
            WebShare.state = root.liveState({ files: [], state: "ended", ended: "expired" })
            verify(!shown("webShareNoFiles"), "not once the link has ended")
        }

        function test_stop_sharing_closes_and_stops() {
            sheet.open()
            WebShare.state = root.liveState({})
            compare(findChild(sheet, "webShareStop").text, "Stop sharing")
            click("webShareStop")
            verify(!sheet.opened)
            compare(WebShare.calls, ["stop"])
        }

        function test_an_ended_link_offers_to_share_again() {
            sheet.open()
            WebShare.state = root.liveState({ state: "ended", ended: "expired" })
            verify(sheet.dismissable)
            verify(shown("webShareShareAgain"))
            verify(!shown("webShareUrl"))
            compare(findChild(sheet, "webShareStop").text, "Done")
            click("webShareShareAgain")
            compare(WebShare.calls, ["restart"])
        }
    }
}
