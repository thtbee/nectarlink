// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The Settings sidebar in a short window (#1158): it scrolls, with a
// scrollbar, and the section shown, or the one Tab moves to, stays in view.
Item {
    id: root
    width: 400
    height: 700

    readonly property var groupList: [
        { id: "devices", title: "Your devices" },
        { id: "features", title: "Features" },
        { id: "app", title: "App" }
    ]
    readonly property var sectionList: {
        const ids = ["devices", "permissions", "install_phone", "calls", "messages", "notifications",
                     "photos", "files", "clipboard", "screen", "camera", "sound", "control", "lock_wake",
                     "appearance", "general", "shortcuts", "agents", "storage", "connection", "updates", "help"]
        return ids.map((id, i) => ({
            id: id,
            group: i < 3 ? "devices" : (i < 14 ? "features" : "app"),
            title: "Section " + id,
            icon: Icons.bolt
        }))
    }

    SettingsNav {
        id: nav
        x: 20
        y: 20
        width: 232
        height: 240
        groups: root.groupList
        categories: root.sectionList
        currentSection: "devices"
        onPicked: (id) => nav.currentSection = id
    }

    SignalSpy { id: pickedSpy; target: nav; signalName: "picked" }

    function find(item, name) {
        if (!item) return null
        if (item.objectName === name) return item
        const kids = item.children || []
        for (let i = 0; i < kids.length; i++) {
            const hit = find(kids[i], name)
            if (hit) return hit
        }
        return null
    }

    function row(id) {
        return find(nav, "settingsNav_" + id)
    }

    // The whole of the row shows in the list.
    function inView(item) {
        const top = item.mapToItem(nav.flick, 0, 0).y
        return top >= -0.5 && top + item.height <= nav.flick.height + 0.5
    }

    TestCase {
        name: "SettingsNav"
        when: windowShown

        property bool savedReduceMotion: false

        function initTestCase() {
            savedReduceMotion = Appearance.reduceMotion
        }

        function init() {
            Appearance.reduceMotion = true
            nav.height = 240
            nav.currentSection = "devices"
            nav.flick.contentY = 0
            pickedSpy.clear()
            waitForRendering(nav, 500)
        }

        function cleanup() {
            Appearance.reduceMotion = savedReduceMotion
        }

        function test_a_short_window_scrolls_with_a_scrollbar() {
            verify(nav.flick.contentHeight > nav.flick.height, "22 sections don't fit in 240 px")
            verify(nav.flick.interactive)
            const rail = root.find(nav, "settingsNavScrollRail")
            verify(rail !== null)
            verify(rail.visible, "a scrollbar shows while the list doesn't fit")
            // Beside the list, clear of the rows.
            verify(rail.x + rail.width - 5 >= nav.flick.width, "the bar sits in the gap past the rows")
        }

        function test_a_tall_window_has_no_scrollbar() {
            nav.height = 1400
            waitForRendering(nav, 500)
            verify(nav.flick.contentHeight <= nav.flick.height)
            verify(!nav.flick.interactive)
            verify(!root.find(nav, "settingsNavScrollRail").visible)
        }

        function test_the_wheel_scrolls_the_list() {
            mouseWheel(nav.flick, nav.flick.width / 2, nav.flick.height / 2, 0, -120)
            tryVerify(() => nav.flick.contentY > 0, 1000, "a notch down moves the list")
        }

        // Every section can be reached, down to the last one.
        function test_the_last_section_can_be_reached() {
            nav.flick.contentY = nav.flick.contentHeight - nav.flick.height
            waitForRendering(nav, 500)
            verify(root.inView(root.row("help")))
            mouseClick(root.row("help"))
            compare(pickedSpy.count, 1)
            compare(pickedSpy.signalArguments[0][0], "help")
        }

        // Search or a link opens a section further down: the list follows.
        function test_the_section_shown_is_kept_in_view() {
            verify(!root.inView(root.row("updates")), "starts out of view")
            nav.currentSection = "updates"
            tryVerify(() => root.inView(root.row("updates")), 1000, "scrolled to the section shown")
            nav.currentSection = "devices"
            tryVerify(() => root.inView(root.row("devices")), 1000, "and back up")
            compare(nav.flick.contentY, 0)
        }

        // A shorter window keeps the section shown in view.
        function test_resizing_keeps_the_section_in_view() {
            nav.height = 900
            nav.currentSection = "storage"
            waitForRendering(nav, 500)
            nav.height = 200
            tryVerify(() => root.inView(root.row("storage")), 1000, "still shows after the window got shorter")
        }

        function test_tab_scrolls_to_the_focused_section() {
            const target = root.row("connection")
            verify(!root.inView(target))
            target.forceActiveFocus(Qt.TabFocusReason)
            tryVerify(() => root.inView(target), 1000, "the focused row shows")
            keyClick(Qt.Key_Return)
            compare(pickedSpy.count, 1)
            compare(pickedSpy.signalArguments[0][0], "connection")
        }

        // Tighter rows: a one-line section takes 36 px.
        function test_rows_are_compact() {
            compare(root.row("calls").height, 36)
        }
    }
}
