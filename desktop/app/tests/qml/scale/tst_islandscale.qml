// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// On a mixed-DPI multi-monitor setup (#1507), AppController.workArea() returns
// the primary monitor's work area in physical pixels, so Nectar Island stays on
// the primary screen and divides by the primary screen's DPR even if Qt tries
// to move it onto a monitor with a different scale.
Item {
    id: root
    width: 100
    height: 100

    IslandWindow {
        id: island
    }

    TestCase {
        name: "IslandScale"
        when: windowShown

        function init() {
            if (Qt.application.screens.length < 2)
                skip("Needs two screens with different scales (scripts/qml-tests.ps1)")
            Preferences.nectarIsland = true
            Preferences.nectarIslandEdge = "bottom"
            Preferences.nectarIslandPosition = "center"
            Preferences.nectarIslandSize = 100
            AppController.workAreaForTest = { x: 0, y: 0, width: 800, height: 560 }
            island.refreshWorkArea()
            PhoneCall.active = true
            PhoneCall.ringing = true
            tryVerify(() => island.visible)
        }

        function cleanup() {
            PhoneCall.ringing = false
            PhoneCall.active = false
            AppController.workAreaForTest = null
            island.refreshWorkArea()
            Preferences.nectarIslandEdge = "top"
            Preferences.nectarIslandPosition = "center"
        }

        function test_stays_on_primary_screen_and_keeps_primary_dpr_on_mixed_dpi() {
            if (island.onWayland)
                skip("Wayland compositor places windows")
            const primary = Qt.application.screens[0]
            const secondary = Qt.application.screens[1]
            verify(primary.devicePixelRatio !== secondary.devicePixelRatio)
            const expectedX = island.targetX
            const expectedY = island.targetY

            // Simulate the OS/Qt assigning the Island to the 2x secondary screen.
            island.screen = secondary

            tryVerify(() => island.screen && island.screen.name === primary.name, 1000, "returns to primary screen")
            compare(island.dpr, primary.devicePixelRatio, "keeps primary screen DPR")
            tryCompare(island, "x", expectedX, 1000)
            tryCompare(island, "y", expectedY, 1000)
        }
    }
}
