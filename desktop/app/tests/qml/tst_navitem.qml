// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// Sidebar rail destinations keep horizontal side padding inside the rail and
// keep their label clear of the window edges (#912).
Item {
    id: root
    width: Theme.railWidth
    height: 120

    NavItem {
        id: nav
        anchors.horizontalCenter: parent.horizontalCenter
        iconPath: Icons.bell
        text: "Notifications"
    }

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

    TestCase {
        name: "NavItem"
        when: windowShown

        function test_rail_item_has_horizontal_padding_inside_rail() {
            verify(Theme.railWidth >= 92, "rail wide enough for side padding")
            const sideGap = (Theme.railWidth - nav.implicitWidth) / 2
            verify(sideGap >= 6, "at least 6 px side margin inside rail")

            const label = root.find(nav, "navLabel")
            verify(label !== null)
            verify(label.width <= nav.implicitWidth - 8, "label keeps 4 px inner margin each side")
            verify(label.width >= 76, "label keeps room for Notifications")
        }

        // Selected is the filled glyph, never a bigger one: hover and
        // selection leave the icon at its size, so it's never resampled.
        function test_selected_fills_the_icon_without_scaling_it() {
            const icon = root.find(nav, "navIcon")
            verify(icon !== null)
            nav.selected = false
            compare(icon.filled, false)
            compare(icon.scale, 1)
            compare(icon.pixelSize, Theme.iconLg)
            nav.selected = true
            compare(icon.filled, true)
            compare(icon.scale, 1)
            compare(icon.pixelSize, Theme.iconLg)
            mouseMove(nav, nav.width / 2, 10)
            compare(icon.scale, 1)
            nav.selected = false
        }
    }
}
