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
                const before = AppController.styleShelfWindowCalls
                AppController.laserX = 1
                AppController.laserY = 1
                tryCompare(AppController, "styleShelfWindowCalls", before + 1)
            } finally {
                AppController.layerShellSupported = false
                AppController.laserX = 0
                AppController.laserY = 0
            }
        }
    }
}
