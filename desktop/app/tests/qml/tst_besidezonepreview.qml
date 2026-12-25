// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import QtTest
import app.nectarlink

// Brief on-screen highlight of the Beside this PC crossing zone (#1462).
Item {
    id: root

    readonly property var twoScreens: [
        { virtualX: -1920, virtualY: 0, width: 1920, height: 1080 },
        { virtualX: 0, virtualY: 0, width: 2560, height: 1440 }
    ]

    BesideZonePreview {
        id: preview
        screens: root.twoScreens
        durationMs: 120
    }

    TestCase {
        name: "BesideZonePreview"
        when: windowShown

        function cleanup() {
            preview.hide()
            preview.screens = root.twoScreens
        }

        function test_zone_rect_picks_outermost_screen_and_position() {
            const leftWhole = preview.zoneRect("left", "whole", 50, root.twoScreens)
            compare(leftWhole, Qt.rect(-1920, 0, 6, 1080))

            const leftTop = preview.zoneRect("left", "top", 25, root.twoScreens)
            compare(leftTop, Qt.rect(-1920, 0, 6, 270))

            const leftMid = preview.zoneRect("left", "middle", 50, root.twoScreens)
            compare(leftMid, Qt.rect(-1920, 270, 6, 540))

            const rightBot = preview.zoneRect("right", "bottom", 25, root.twoScreens)
            compare(rightBot, Qt.rect(2554, 1080, 6, 360))

            compare(preview.zoneRect("", "whole", 50, root.twoScreens), Qt.rect(0, 0, 0, 0))
        }

        function test_a_device_above_lights_up_the_top_of_a_screen_with_none_above() {
            // Both of them have a top edge that crosses: the first is the main one.
            compare(preview.zoneRect("top", "whole", 50, root.twoScreens), Qt.rect(-1920, 0, 1920, 6))
            compare(preview.zoneRect("top", "top", 25, root.twoScreens), Qt.rect(-1920, 0, 480, 6))
            compare(preview.zoneRect("top", "middle", 50, root.twoScreens), Qt.rect(-1440, 0, 960, 6))
            compare(preview.zoneRect("top", "bottom", 25, root.twoScreens), Qt.rect(-480, 0, 480, 6))
            const stacked = [
                { virtualX: 0, virtualY: 0, width: 1920, height: 1080 },
                { virtualX: 200, virtualY: -1080, width: 1920, height: 1080 }
            ]
            compare(preview.zoneRect("top", "whole", 50, stacked), Qt.rect(200, -1080, 1920, 6), "the upper one")
            compare(preview.zoneRect("top", "whole", 50, []), Qt.rect(0, 0, 0, 0))
        }

        function test_show_displays_briefly_and_hides_after_timeout() {
            preview.show("right", "middle", 50)
            tryVerify(() => preview.window !== null && preview.window.visible)
            compare(preview.window.x, 2554)
            compare(preview.window.y, 360)
            compare(preview.window.width, 6)
            compare(preview.window.height, 720)
            // After durationMs, it hides and clears the zone.
            tryVerify(() => preview.previewZone.width === 0, 1000)
            tryVerify(() => preview.window === null || !preview.window.visible, 1000)
        }

        function test_hide_clears_immediately() {
            preview.show("left", "top", 15)
            tryVerify(() => preview.window !== null && preview.window.visible)
            preview.hide()
            compare(preview.previewZone.width, 0)
            tryVerify(() => preview.window === null || !preview.window.visible)
        }
    }
}
