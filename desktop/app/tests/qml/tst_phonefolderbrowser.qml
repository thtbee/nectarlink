// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Picking the phone side of a synced folder by browsing the phone (#1358):
// it lists the phone's storage when started, opens folders and goes back up,
// picks the folder shown but never the storage itself, says when a folder is
// picked already, and lets the listing go when stopped.
Item {
    id: root
    width: 480
    height: 320

    PhoneFolderBrowser {
        id: browser
        anchors.fill: parent
        deviceId: "phone"
        property var got: []
        onChosen: (path) => got = got.concat([path])
    }

    function find(item, name) {
        if (item.objectName === name)
            return item
        const kids = item.children
        for (let i = 0; i < kids.length; i++) {
            const found = find(kids[i], name)
            if (found)
                return found
        }
        return null
    }

    TestCase {
        name: "PhoneFolderBrowser"
        when: windowShown

        function init() {
            PhonePicker.reset()
            browser.got = []
            browser.picked = []
        }

        function test_it_lists_the_phones_storage_when_started() {
            browser.start()
            compare(PhonePicker.opened, ["phone"])
            compare(PhonePicker.listed, [""])
            verify(browser.loading)
            verify(!find(browser, "phoneFolderUse").enabled, "nothing to pick while it lists")
            PhonePicker.fill("", ["DCIM", "Download", "WhatsApp"])
            const list = find(browser, "phoneFolderList")
            verify(list.visible)
            compare(list.count, 3)
            verify(!find(browser, "phoneFolderUse").enabled, "the storage itself isn't a folder to sync")
            verify(!find(browser, "phoneFolderUp").enabled)
        }

        function test_a_folder_opens_and_is_picked() {
            browser.start()
            PhonePicker.fill("", ["DCIM", "Download"])
            browser.openFolder("DCIM")
            compare(PhonePicker.listed, ["", "DCIM"])
            PhonePicker.fill("DCIM", ["Camera", "Screenshots"])
            verify(find(browser, "phoneFolderUp").enabled)
            const use = find(browser, "phoneFolderUse")
            verify(use.enabled)
            browser.choose()
            compare(browser.got, ["DCIM"])
            browser.openFolder("DCIM/Camera")
            PhonePicker.fill("DCIM/Camera", [])
            verify(find(browser, "phoneFolderEmpty").visible, "a folder with no folders says it can be used")
            browser.choose()
            compare(browser.got, ["DCIM", "DCIM/Camera"])
        }

        function test_up_goes_to_the_folder_above() {
            browser.start()
            PhonePicker.fill("Android/media", ["com.whatsapp"])
            compare(browser.parentPath, "Android")
            mouseClick(find(browser, "phoneFolderUp"))
            compare(PhonePicker.listed[PhonePicker.listed.length - 1], "Android")
        }

        function test_a_folder_picked_already_isnt_picked_again() {
            browser.picked = ["Download"]
            browser.start()
            PhonePicker.fill("Download", ["Receipts"])
            verify(browser.currentPicked)
            verify(!find(browser, "phoneFolderUse").enabled)
            browser.choose()
            compare(browser.got, [])
        }

        // The visible item with this text.
        function named(item, text) {
            if (item.visible && item.text === text)
                return item
            const kids = item.children
            for (let i = 0; i < kids.length; i++) {
                const found = named(kids[i], text)
                if (found)
                    return found
            }
            return null
        }

        function test_a_folder_it_cant_open_says_why_and_tries_again() {
            browser.start()
            PhonePicker.folder = "Documents"
            PhonePicker.filesStatus = "off"
            verify(find(browser, "phoneFolderNotice").visible)
            verify(!find(browser, "phoneFolderList").visible)
            verify(!find(browser, "phoneFolderUse").enabled)
            const again = named(browser, "Try again")
            verify(again !== null)
            waitForPolish(again.Window.window)
            mouseClick(again)
            compare(PhonePicker.listed[PhonePicker.listed.length - 1], "Documents", "the same folder once more")
            PhonePicker.fill("Documents", ["Receipts"])
            verify(find(browser, "phoneFolderList").visible)
        }

        function test_stop_lets_the_listing_go() {
            browser.start()
            browser.stop()
            compare(PhonePicker.closes, 1)
        }
    }
}
