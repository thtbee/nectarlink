// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Sharing one Wi-Fi network with a phone (#1781): the question about one a phone gives, and
// the sheet for giving one.
Item {
    id: root
    width: 800
    height: 700

    WifiOfferSheet { id: question }
    WifiShareSheet { id: sheet }

    function named(name) {
        return findIn(root, name)
    }
    function findIn(item, name) {
        for (let i = 0; i < item.children.length; i++) {
            const child = item.children[i]
            if (child.objectName === name)
                return child
            const found = findIn(child, name)
            if (found)
                return found
        }
        return null
    }

    TestCase {
        name: "WifiShare"
        when: windowShown

        function init() {
            WifiShare.offer = "{}"
            WifiShare.share = "{}"
            tryVerify(() => !question.visible && !sheet.visible)
            WifiShare.calls = []
        }

        function offer(changes) {
            WifiShare.offer = JSON.stringify(Object.assign({
                id: "a1", deviceName: "Pixel 9", network: "Cafe Lumen", open: false, stage: "ask"
            }, changes || {}))
        }
        function share(stage, more) {
            WifiShare.share = JSON.stringify(Object.assign({ stage: stage, device: "p1", deviceName: "Pixel 9" }, more || {}))
        }

        function test_a_press_meant_for_something_else_saves_nothing() {
            offer()
            tryVerify(() => question.opened)
            compare(named("wifiOfferNetwork").text, "Cafe Lumen")
            verify(named("wifiOfferNo").activeFocus, "the question starts on No")
            verify(!named("wifiOfferJoin").enabled && !named("wifiOfferSave").enabled, "not at once")
            tryVerify(() => named("wifiOfferJoin").enabled)
            named("wifiOfferJoin").clicked()
            named("wifiOfferSave").clicked()
            compare(WifiShare.calls.join(), "accept:a1:true,accept:a1:false")
        }

        function test_closing_the_question_is_a_no() {
            offer()
            tryVerify(() => question.opened)
            keyClick(Qt.Key_Escape)
            compare(WifiShare.calls.join(), "decline:a1")
            // Once it's being saved, there's nothing left to turn down.
            WifiShare.offer = "{}"
            offer({ id: "a2" })
            offer({ id: "a2", stage: "working" })
            WifiShare.calls = []
            keyClick(Qt.Key_Escape)
            verify(question.opened)
            compare(WifiShare.calls.length, 0)
        }

        function test_an_open_network_comes_with_a_warning() {
            offer({ open: true })
            tryVerify(() => question.opened)
            verify(named("wifiOfferText").text.includes("no password"))
        }

        function test_a_hidden_network_says_so() {
            offer()
            tryVerify(() => question.opened)
            verify(!named("wifiOfferHidden").visible)
            offer({ id: "a3", hidden: true })
            tryVerify(() => named("wifiOfferHidden").visible)
        }

        function test_where_nothing_can_be_saved_the_password_is_copied() {
            offer({ stage: "copy" })
            tryVerify(() => question.opened)
            verify(!named("wifiOfferJoin").visible && !named("wifiOfferSave").visible)
            named("wifiOfferCopy").clicked()
            compare(WifiShare.calls.join(), "copy:a1")
        }

        function test_the_list_shows_what_cant_be_shared_without_a_button() {
            share("list", { networks: [
                { id: "Home", name: "Home", note: "Connected", shareable: true },
                { id: "Office", name: "Office", note: "A work or school network can't be shared.", shareable: false }
            ] })
            tryVerify(() => sheet.opened)
            const list = named("wifiShareList")
            tryCompare(list, "count", 2)
            tryVerify(() => list.itemAtIndex(0) && list.itemAtIndex(1))
            verify(!list.itemAtIndex(0).dimmed && list.itemAtIndex(1).dimmed)
            named("wifiShareType").clicked()
            compare(WifiShare.calls.join(), "type")
        }

        function test_a_typed_password_is_hidden_and_forgotten() {
            share("type", { network: "", problem: "" })
            tryVerify(() => sheet.opened)
            const name = named("wifiShareName"), password = named("wifiSharePassword")
            compare(password.echoMode, TextInput.Password)
            verify(!named("wifiShareGo").enabled)
            name.text = "Cafe Lumen"
            password.text = "correct horse"
            verify(named("wifiShareGo").enabled)
            named("wifiShareGo").clicked()
            compare(WifiShare.calls.join(), "typed:Cafe Lumen:correct horse")
            share("sending", { network: "Cafe Lumen" })
            compare(password.text, "")
        }

        function test_waiting_ends_only_with_cancel() {
            share("waiting", { network: "Cafe Lumen" })
            tryVerify(() => sheet.opened)
            keyClick(Qt.Key_Escape)
            verify(sheet.opened)
            compare(WifiShare.calls.length, 0)
            named("wifiShareClose").clicked()
            compare(WifiShare.calls.join(), "close")
            share("ended", { title: "Pixel 9 has Cafe Lumen now", note: "" })
            compare(named("wifiShareTitle").text, "Pixel 9 has Cafe Lumen now")
            keyClick(Qt.Key_Escape)
            compare(WifiShare.calls.join(), "close,close")
        }
    }
}
