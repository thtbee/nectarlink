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

        // A phone on the right of the second screen, and a PC above the first.
        readonly property var layout: ({
            monitors: [
                { id: "main", main: true, x: 0, y: 0, width: 3840, height: 2160 },
                { id: "side", main: false, x: -1920, y: 0, width: 1920, height: 1080 }
            ],
            places: [
                { device: "phone", side: "right", off: false, at: [{ monitor: "main", from: 0, to: 1 }] },
                { device: "pc", side: "top", off: false,
                  at: [{ monitor: "side", from: 0, to: 1 }, { monitor: "main", from: 0, to: 1 }] },
                { device: "away", side: "left", off: false, at: [] },
                { device: "off", side: "left", off: true, at: [{ monitor: "side", from: 0, to: 1 }] }
            ]
        })

        function test_the_zone_is_on_the_edge_of_its_own_screen() {
            const zone = (x, side, from, to, position, percent) =>
                preview.zoneRect(x, 0, side, from, to, { zonePosition: position, zoneHeight: percent }, root.twoScreens)
            compare(zone(-1920, "left", 0, 1, "whole", 50), Qt.rect(-1920, 0, 6, 1080))
            compare(zone(-1920, "left", 0, 1, "top", 25), Qt.rect(-1920, 0, 6, 270))
            compare(zone(-1920, "left", 0, 1, "middle", 50), Qt.rect(-1920, 270, 6, 540))
            // In the screen's own size, whatever its scaling makes of the monitor's.
            compare(zone(0, "right", 0, 1, "bottom", 25), Qt.rect(2554, 1080, 6, 360))
            compare(zone(-1920, "top", 0, 1, "middle", 50), Qt.rect(-1440, 0, 960, 6))
            compare(zone(-1920, "top", 0, 1, "bottom", 25), Qt.rect(-480, 0, 480, 6))
            compare(zone(-1920, "bottom", 0, 1, "top", 25), Qt.rect(-1920, 1074, 480, 6))
            // Another screen is against its upper quarter.
            compare(zone(0, "right", 0.25, 1, "whole", 50), Qt.rect(2554, 360, 6, 1080))
            compare(zone(0, "right", 0.25, 1, "top", 50), Qt.rect(2554, 360, 6, 540))
            // Where the user dragged it, of the free part.
            const own = { zonePosition: "own", zoneFrom: 25, zoneTo: 75 }
            compare(preview.zoneRect(0, 0, "right", 0.25, 1, own, root.twoScreens), Qt.rect(2554, 630, 6, 540))
            compare(zone(77, "right", 0, 1, "whole", 50), Qt.rect(0, 0, 0, 0), "no such screen")
        }

        function test_only_a_device_that_is_there_lights_up() {
            for (const device of ["away", "off", "nobody"]) {
                preview.show(device, layout, {})
                compare(preview.previewZone.width, 0, device)
            }
            preview.show("pc", layout, {})
            compare(preview.previewZone, Qt.rect(0, 0, 2560, 6), "at the main one of its two")
        }

        function test_show_displays_briefly_and_hides_after_timeout() {
            preview.show("phone", layout, { zonePosition: "middle", zoneHeight: 50 })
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
            preview.show("phone", layout, {})
            tryVerify(() => preview.window !== null && preview.window.visible)
            preview.hide()
            compare(preview.previewZone.width, 0)
            tryVerify(() => preview.window === null || !preview.window.visible)
        }
    }
}
