// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Your reports: a reply being written stays while the answers are read
// again, and goes only once it's sent.
Item {
    id: root
    width: 800
    height: 900

    YourReportsSheet { id: sheet }

    function report(rid, issue, extra) {
        return Object.assign({ rid: rid, issue: issue, at: 1795000000, closed: false, canReply: true, loaded: true, answers: [] }, extra)
    }
    function show(list) { Report.conversations = JSON.stringify(list) }

    TestCase {
        name: "YourReportsSheet"
        when: windowShown

        function init() {
            Report.replies = []
            Report.replyState = ""
            Report.focusRid = ""
            root.show([root.report("b", 2), root.report("a", 1)])
            sheet.open()
        }
        function cleanup() {
            sheet.close()
            sheet.sendingRid = ""
            sheet.drafts = ({})
            root.show([])
        }
        function field(rid) { return findChild(sheet, "replyText:" + rid) }

        function test_a_reply_being_written_stays_while_answers_load() {
            const text = field("a")
            text.text = "It happens on Wi-Fi"
            root.show([root.report("b", 2, { loaded: false }), root.report("a", 1, { loaded: false })])
            const answer = { who: "team", login: "", text: "Which phone?", at: "2026-12-01T10:00:00Z" }
            root.show([root.report("c", 3), root.report("b", 2), root.report("a", 1, { answers: [answer] })])
            verify(field("a") === text, "the same field")
            compare(text.text, "It happens on Wi-Fi")
            compare(field("c").text, "")
        }

        function test_a_reply_is_still_there_when_its_card_comes_back() {
            field("a").text = "It happens on Wi-Fi"
            root.show([])
            root.show([root.report("a", 1)])
            compare(field("a").text, "It happens on Wi-Fi")
        }

        function test_only_the_reply_that_was_sent_goes() {
            field("a").text = "Yes"
            field("b").text = "Still writing"
            findChild(sheet, "replySend:a").clicked()
            compare(Report.replies.length, 1)
            compare(Report.replies[0].rid, "a")
            verify(!findChild(sheet, "replySend:b").enabled, "one at a time")
            compare(field("a").text, "Yes")
            Report.replyState = "sent"
            compare(field("a").text, "")
            compare(field("b").text, "Still writing")
            verify(findChild(sheet, "replySend:b").enabled)
        }

        function test_a_reply_that_couldnt_be_sent_stays() {
            field("a").text = "Yes"
            findChild(sheet, "replySend:a").clicked()
            Report.replyState = "later"
            compare(field("a").text, "Yes")
            verify(findChild(sheet, "replySend:a").enabled)
        }
    }
}
