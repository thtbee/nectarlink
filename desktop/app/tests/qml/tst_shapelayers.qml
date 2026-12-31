// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Where the processor draws, an icon scrolled out of a list is cut off with
// it, and nothing is drawn behind an icon (#1838). Only
// QT_QUICK_BACKEND=software draws the way that failed.
Rectangle {
    id: root
    width: 100
    height: 160
    color: "#ffffff"

    Component {
        id: listComponent
        Flickable {
            width: 100
            height: 60
            contentHeight: 300
            clip: true
            property alias icon: check
            StrokeIcon { id: check; x: 10; y: 100; width: 20; height: 20; path: "M4 12 L20 12"; color: "#000000" }
        }
    }

    TestCase {
        name: "ShapeLayers"
        when: windowShown

        function init() { Appearance.withoutCard = true }
        function cleanup() { Appearance.withoutCard = false }

        // Whether anything but the page's white is drawn there.
        function drawnIn(x, y, width, height) {
            const picture = grabImage(root)
            for (let row = y; row < y + height; ++row) {
                for (let column = x; column < x + width; ++column) {
                    if (!Qt.colorEqual(picture.pixel(column, row), "#ffffff"))
                        return true
                }
            }
            return false
        }

        function test_an_icon_out_of_view_is_not_drawn() {
            const list = createTemporaryObject(listComponent, root)
            verify(list.icon.layer.enabled)
            waitForRendering(root, 500)
            verify(!drawnIn(0, 60, 100, 100), "below the list")
            list.contentY = 90
            tryVerify(() => drawnIn(10, 10, 20, 20), 2000, "it shows once scrolled to")
            verify(!drawnIn(10, 10, 20, 4), "nothing behind it")
        }
    }
}
