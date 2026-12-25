// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Open a link on another PC (#731): the copied link is filled in, only a
// link or address can be sent, and sending goes to that PC and closes.
Item {
    id: root
    width: 800
    height: 600

    OpenLinkSheet { id: sheet }

    TestCase {
        name: "OpenLinkSheet"
        when: windowShown

        function init() {
            AppController.copiedLinkForTest = ""
            AppController.linksOpened = []
        }
        function cleanup() { sheet.close() }

        function address() { return findChild(sheet, "openLinkAddress") }
        function sendButton() { return findChild(sheet, "openLinkSend") }
        function problem() { return findChild(sheet, "openLinkProblem") }

        function test_the_copied_link_is_filled_in_and_selected() {
            AppController.copiedLinkForTest = "https://example.com/a"
            sheet.openFor("pc1", "Work laptop")
            verify(sheet.opened)
            compare(address().text, "https://example.com/a")
            compare(address().selectedText, "https://example.com/a")
            tryVerify(() => address().activeFocus)
            compare(sendButton().text, "Open on Work laptop")
            verify(sendButton().enabled)
            verify(!problem().visible)
        }

        function test_nothing_copied_starts_empty_and_waits_for_a_link() {
            sheet.openFor("pc1", "Work laptop")
            compare(address().text, "")
            verify(!sendButton().enabled)
            // Empty isn't a problem yet.
            verify(!problem().visible)
        }

        function test_words_that_arent_a_link_say_so_and_dont_send() {
            sheet.openFor("pc1", "Work laptop")
            address().text = "just some words"
            verify(problem().visible)
            verify(!sendButton().enabled)
            sheet.send()
            compare(AppController.linksOpened, [])
            verify(sheet.opened)
        }

        function test_sending_goes_to_that_pc_and_closes() {
            sheet.openFor("pc1", "Work laptop")
            address().text = "  https://example.org/b  "
            mouseClick(sendButton())
            compare(AppController.linksOpened, ["pc1|https://example.org/b"])
            verify(!sheet.opened)
        }

        function test_enter_sends_too() {
            AppController.copiedLinkForTest = "geo:51.5072,-0.1276"
            sheet.openFor("pc2", "Desk")
            tryVerify(() => address().activeFocus)
            keyClick(Qt.Key_Return)
            compare(AppController.linksOpened, ["pc2|geo:51.5072,-0.1276"])
            verify(!sheet.opened)
        }

        function test_reopening_for_another_pc_starts_fresh() {
            sheet.openFor("pc1", "Work laptop")
            address().text = "https://example.com/old"
            sheet.close()
            AppController.copiedLinkForTest = ""
            sheet.openFor("pc2", "Desk")
            compare(address().text, "")
            compare(sendButton().text, "Open on Desk")
        }
    }
}
