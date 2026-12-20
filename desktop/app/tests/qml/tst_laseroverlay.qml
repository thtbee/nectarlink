// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

Item {
    LaserOverlay { id: laser }

    TestCase {
        name: "LaserOverlay"
        when: windowShown

        function test_diagonal_move_updates_the_layer_once() {
            AppController.layerShellSupported = true
            try {
                const before = ClipboardOverlays.styleShelfWindowCalls
                ClipboardOverlays.laserX = 1
                ClipboardOverlays.laserY = 1
                tryCompare(ClipboardOverlays, "styleShelfWindowCalls", before + 1)
            } finally {
                AppController.layerShellSupported = false
                ClipboardOverlays.laserX = 0
                ClipboardOverlays.laserY = 0
            }
        }
    }
}
