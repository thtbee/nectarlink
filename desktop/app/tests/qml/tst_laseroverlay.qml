// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import QtQml
import app.nectarlink

Item {
    LaserOverlay { id: laser }
    // As App.qml has it: in an object with no window of its own.
    QtObject {
        id: app
        readonly property LaserDot laserDot: LaserDot {}
    }

    TestCase {
        name: "LaserOverlay"
        when: windowShown

        // A Loader there kept the window hidden, so nobody saw the dot.
        function test_the_dot_shows_while_the_laser_is_on() {
            verify(!app.laserDot.object)
            ClipboardOverlays.laserActive = true
            try {
                tryVerify(() => app.laserDot.object && app.laserDot.object.visible)
            } finally {
                ClipboardOverlays.laserActive = false
            }
            tryVerify(() => !app.laserDot.object)
        }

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
