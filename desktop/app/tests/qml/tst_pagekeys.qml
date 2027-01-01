// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Who has the keyboard as you go from page to page, with the real pages: the
// one that comes, from the moment it's asked for, where it was there before.
// A Delete or an Enter is never for the page that's only still seen.
Item {
    id: root
    width: 100
    height: 100

    ListModel { id: notes }
    Window {
        id: win
        property bool placing: host.switching
        width: 1100
        height: 760
        RailNavList {
            id: rail
            spacing: 4
            currentPage: host.current
            onPageSelected: (key) => host.current = key
        }
        PageHost {
            id: host
            x: 100
            width: 1000
            height: 760
            live: false
            current: "notifications"
            preloadDelay: 60000
            order: ["notifications", "messages", "settings"]
            readonly property var files: ({ notifications: "NotificationsPage", messages: "MessagesPage", settings: "SettingsPage" })
            onPageLoaded: (key, item) => { if (key === "notifications") item.notificationModel = notes }
            sourceFor: key => Qt.resolvedUrl("../../qml/pages/" + files[key] + ".qml")
        }
        Loader {
            id: palette
            anchors.fill: parent
            active: false
            sourceComponent: CommandPalette {}
        }
    }

    function note(i) {
        return { deviceId: "d", deviceName: "Pixel 9", key: "n" + i, app: "app." + i, appName: "App " + i,
                 title: "Title " + i, text: "Something somebody wrote", sub: "", when: Date.now(), iconUrl: "", imageId: "",
                 actions: "[]", replyAction: "", replyLabel: "", replies: "[]", otpCode: "", live: "", ongoing: false,
                 groupCount: 1, groupIndex: 0, groupExpanded: false, groupSummary: "" }
    }

    TestCase {
        name: "PageKeys"
        when: windowShown

        function initTestCase() {
            win.show()
            win.requestActivate()
            verify(waitForRendering(win.contentItem, 5000))
        }
        function init() {
            Appearance.reduceMotion = false
            Preferences.settingsLayout = "sidebar"
            NotificationList.reset()
            notes.clear()
            for (let i = 0; i < 4; i++)
                notes.append(root.note(i))
            NotificationList.count = 4
            NotificationList.visibleCount = 4
            host.current = "notifications"
            host.live = true
            tryVerify(() => host.currentItem !== null, 5000)
            still()
        }
        function cleanup() {
            host.live = false
            NotificationList.reset()
            Appearance.reduceMotion = true
        }
        function still() { tryCompare(host, "switching", false, 5000) }
        // The page, or what it stands in, for Tab to start from.
        function has(key) {
            if (win.activeFocusItem === host.itemFor(key).parent)
                return true
            for (let p = win.activeFocusItem; p; p = p.parent)
                if (p === host.itemFor(key)) return true
            return false
        }
        // A notification that has the keyboard: Delete would dismiss it.
        function noted() {
            const list = findChild(host.itemFor("notifications"), "notificationsRepeater")
            tryVerify(() => list.itemAtIndex(1) !== null, 2000)
            const row = list.itemAtIndex(1)
            row.forceActiveFocus(Qt.TabFocusReason)
            verify(row.activeFocus)
            return row
        }

        function test_delete_and_enter_right_after_a_switch_data() {
            return [{ tag: "moving", reduced: false }, { tag: "reduced motion", reduced: true }]
        }
        function test_delete_and_enter_right_after_a_switch(data) {
            Appearance.reduceMotion = data.reduced
            // Not built yet: until it is, a key is for nobody.
            const row = noted()
            host.current = "settings"
            keyClick(Qt.Key_Delete)
            keyClick(Qt.Key_Return)
            compare(NotificationList.dismissCalls.length, 0)
            tryVerify(() => host.itemFor("settings") !== null, 5000)
            verify(has("settings"), "there at once as it's built")
            keyClick(Qt.Key_Delete)
            still()
            const search = findChild(host.itemFor("settings"), "settingsSearchInput")
            search.forceActiveFocus(Qt.TabFocusReason)
            search.text = "ab"
            // Back, and in the same moment it's where it was.
            host.current = "notifications"
            verify(row.activeFocus)
            verify(Theme.focusVisible(row), "with its ring")
            compare(NotificationList.dismissCalls.length, 0)
            // And forth again in the middle of it.
            wait(40)
            host.current = "settings"
            verify(search.activeFocus)
            keyClick(Qt.Key_Delete)
            keyClick(Qt.Key_X)
            compare(NotificationList.dismissCalls.length, 0)
            compare(search.text.length, 3, "a letter goes to the page that comes")
            wait(40)
            host.current = "notifications"
            keyClick(Qt.Key_X)
            compare(search.text.length, 3)
            keyClick(Qt.Key_Delete)
            compare(NotificationList.dismissCalls.length, 1, "now it is for the notification")
            still()
            search.text = ""
        }

        // Screen readers say what gets the keyboard: once, and nothing between.
        function test_what_had_it_gets_it_once() {
            const row = noted()
            host.current = "messages"
            tryVerify(() => host.itemFor("messages") !== null, 5000)
            still()
            const seen = []
            const note = () => seen.push(win.activeFocusItem)
            win.activeFocusItemChanged.connect(note)
            host.current = "notifications"
            still()
            win.activeFocusItemChanged.disconnect(note)
            compare(seen.filter(i => i === row).length, 1)
            verify(row.activeFocus)
        }

        function test_the_side_bar_keeps_it() {
            const row = noted()
            const item = findChild(win.contentItem, "navItem_messages")
            item.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Return)
            compare(host.current, "messages")
            verify(item.activeFocus)
            tryVerify(() => host.itemFor("messages") !== null, 5000)
            still()
            verify(item.activeFocus)
            host.current = "notifications"
            verify(item.activeFocus && !row.activeFocus)
        }

        // Ctrl+K, a page, Enter: it closes, which gives the keyboard back to
        // the page under it, and then the other page is shown.
        function test_a_page_picked_in_the_command_palette_gets_it() {
            const row = noted()
            palette.active = true
            tryVerify(() => palette.item && !row.activeFocus, 2000)
            palette.item.close()
            host.current = "messages"
            keyClick(Qt.Key_Delete)
            compare(NotificationList.dismissCalls.length, 0)
            tryVerify(() => host.itemFor("messages") !== null, 5000)
            verify(has("messages"))
            still()
            verify(has("messages"))
            palette.active = false
        }

        // The row it was in went while another page was shown.
        function test_what_had_it_is_gone() {
            noted()
            host.current = "messages"
            tryVerify(() => host.itemFor("messages") !== null, 5000)
            still()
            notes.clear()
            NotificationList.count = NotificationList.visibleCount = 0
            wait(300)
            host.current = "notifications"
            verify(has("notifications"))
            still()
        }
    }
}
