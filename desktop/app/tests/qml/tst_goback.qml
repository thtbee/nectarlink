// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Going back to the version before: the sheet says what it leaves out, only
// goes back on its button, and offers nothing when it can't.
Item {
    id: root
    width: 900
    height: 700

    GoBackSheet { id: sheet }
    WelcomePage { id: welcome; anchors.fill: parent; visible: false }

    TestCase {
        name: "GoBack"
        when: windowShown

        function init() {
            Updater.goBackTo = "0.1.9"
            sheet.open()
        }

        function cleanup() {
            sheet.close()
        }

        function test_it_says_what_is_kept() {
            const detail = findChild(sheet, "goBackDetail")
            verify(detail)
            sheet.keeps = "everything"
            verify(detail.text.indexOf("stays as it is") >= 0, detail.text)
            sheet.keeps = "copy"
            verify(detail.text.indexOf("copy from before the update") >= 0, detail.text)
        }

        function test_only_its_button_goes_back() {
            const button = findChild(sheet, "goBackConfirm")
            verify(button)
            sheet.keeps = "copy"
            const before = Updater.goBackCalls
            sheet.close()
            compare(Updater.goBackCalls, before)
            sheet.open()
            button.clicked()
            compare(Updater.goBackCalls, before + 1)
            verify(!sheet.opened)
        }

        function test_an_app_that_cant_start_its_core_offers_it_too() {
            sheet.close()
            const button = findChild(welcome, "welcomeGoBack")
            verify(button)
            welcome.visible = true
            const status = AppController.status
            AppController.status = "failed"
            verify(button.visible)
            compare(button.text, "Go back to 0.1.9")
            button.clicked()
            const own = findChild(welcome, "goBackConfirm")
            verify(own, "the sheet opens")
            const before = Updater.goBackCalls
            own.clicked()
            compare(Updater.goBackCalls, before + 1)
            Updater.goBackTo = ""
            verify(!button.visible)
            AppController.status = status
            welcome.visible = false
        }

        function test_without_a_copy_there_is_no_way_back() {
            sheet.keeps = "nothing"
            verify(!findChild(sheet, "goBackConfirm").visible)
        }
    }
}
