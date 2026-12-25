// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Something shared from another app with several devices to choose from:
// it goes only where it's sent by a pick, and nowhere when the sheet closes.
Item {
    id: root
    width: 900
    height: 700

    ShareToSheet { id: sheet }

    TestCase {
        name: "ShareToSheet"
        when: windowShown

        function init() {
            ShareTo.waiting = ""
            ShareTo.picked = []
            ShareTo.cancels = 0
        }
        function share() {
            ShareTo.waiting = JSON.stringify({
                what: "Trip.pdf",
                devices: [
                    { id: "a", name: "Pixel", kind: "phone", online: true },
                    { id: "b", name: "Office", kind: "pc", online: false }
                ]
            })
            waitForPolish(root.Window.window)
        }

        function test_it_asks_and_sends_only_to_the_device_picked() {
            verify(!sheet.opened)
            share()
            verify(sheet.opened)
            compare(findChild(sheet, "shareToWhat").text, "Trip.pdf")
            compare(findChild(sheet, "shareToDevices").count, 2)
            compare(ShareTo.picked.length, 0, "nothing goes by itself")
            tryVerify(() => findChild(sheet, "shareTo:b") !== null)
            waitForRendering(sheet, 500)
            mouseClick(findChild(sheet, "shareTo:b"))
            compare(ShareTo.picked, ["b"])
            verify(!sheet.opened)
        }

        function test_cancel_and_escape_send_nothing() {
            share()
            findChild(sheet, "shareToCancel").clicked()
            compare(ShareTo.cancels, 1)
            verify(!sheet.opened)
            share()
            verify(sheet.opened)
            keyClick(Qt.Key_Escape)
            compare(ShareTo.cancels, 2)
            verify(!sheet.opened)
            share()
            verify(sheet.opened, "the next one asks again")
            compare(ShareTo.picked.length, 0)
        }
    }
}
