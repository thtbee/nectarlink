// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Report a problem: the area starts at the guess, the report is made from
// what was written, parts can be left out, and Open on GitHub copies the
// report first.
Item {
    id: root
    width: 800
    height: 900

    ReportSheet { id: sheet }

    TestCase {
        name: "ReportSheet"
        when: windowShown

        function init() {
            Report.guessed = "files"
            Report.lastPrepare = null
            Report.githubOpened = 0
            Report.sends = 0
            Report.sendState = ""
            Report.sentIssue = 0
            AppController.copied = ""
            sheet.open()
            wait(0)
        }
        function cleanup() {
            findChild(sheet, "reportDescription").text = ""
            sheet.close()
        }

        function test_opens_on_the_guessed_area() {
            compare(sheet.step, 0)
            compare(sheet.area, "files")
            compare(sheet.parts, 31)
        }

        function test_next_makes_the_report_from_what_was_written() {
            sheet.area = "audio"
            sheet.makeReport()
            compare(Report.lastPrepare.area, "audio")
            compare(Report.lastPrepare.parts, 31)
            verify(Report.lastPrepare.justNow)
        }

        function test_leaving_a_part_out_makes_it_again() {
            sheet.step = 1
            sheet.makeReport()
            verify(Report.preview.indexOf("log") >= 0)
            sheet.togglePart(16)
            compare(Report.lastPrepare.parts, 15)
            verify(Report.preview.indexOf("log") < 0)
            sheet.togglePart(16)
            compare(Report.lastPrepare.parts, 31)
        }

        // The phone's user taps Share once for a report.
        function test_the_paired_devices_are_asked_once() {
            sheet.step = 1
            sheet.makeReport()
            compare(Report.lastPrepare.ask, 2)
            sheet.togglePart(8)
            compare(Report.lastPrepare.ask, 0)
            // Back, a word fixed, Next.
            sheet.step = 0
            sheet.step = 1
            sheet.makeReport()
            compare(Report.lastPrepare.ask, 1)
            sheet.togglePart(16)
            compare(Report.lastPrepare.ask, 0)
            sheet.togglePart(16)
            compare(Report.lastPrepare.ask, 1)
            // Opened again: a new report.
            sheet.close()
            sheet.open()
            sheet.makeReport()
            compare(Report.lastPrepare.ask, 2)
        }

        // Reports with nothing written could seldom be answered (#1556, #1602). Still
        // possible to send: the log may be enough.
        function test_says_when_nothing_was_written() {
            const note = findChild(sheet, "reportNothingWritten")
            verify(note)
            sheet.step = 1
            sheet.makeReport()
            tryVerify(() => note.visible)
            verify(findChild(sheet, "reportSend").enabled)
            findChild(sheet, "reportDescription").text = "The picture froze"
            tryVerify(() => !note.visible)
        }

        function test_send_files_it_once() {
            sheet.step = 1
            sheet.makeReport()
            const send = findChild(sheet, "reportSend")
            verify(send.enabled)
            send.clicked()
            compare(Report.sends, 1)
            compare(Report.sentIssue, 412)
            verify(!send.enabled)
        }

        function test_reopening_starts_over() {
            sheet.step = 1
            sheet.area = "calls"
            sheet.close()
            sheet.open()
            compare(sheet.step, 0)
            compare(sheet.area, "files")
        }

        function test_what_was_written_is_there_until_its_sent() {
            const description = findChild(sheet, "reportDescription")
            sheet.area = "calls"
            description.text = "It rang twice"
            sheet.step = 1
            // A click outside closes it.
            mouseClick(sheet, 5, 5)
            verify(!sheet.opened)
            Report.sendState = ""
            sheet.open()
            compare(sheet.step, 0)
            compare(sheet.area, "calls")
            compare(description.text, "It rang twice")

            sheet.step = 1
            sheet.makeReport()
            findChild(sheet, "reportSend").clicked()
            sheet.close()
            Report.sendState = ""
            sheet.open()
            compare(description.text, "")
            compare(sheet.area, "files")
        }

        function test_what_couldnt_be_sent_stays() {
            const description = findChild(sheet, "reportDescription")
            description.text = "It rang twice"
            sheet.sendingWords = sheet.words()
            Report.sendState = "limited"
            sheet.close()
            sheet.open()
            compare(description.text, "It rang twice")
        }
    }
}
