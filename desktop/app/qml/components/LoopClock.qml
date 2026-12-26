// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// The clock of something that moves for as long as it takes: a spinner, a
// transfer's sheen, a pulse. It ticks 30 times a second (60 with `frameMs:
// 16`) on a plain timer, whatever the screen's rate, so waiting for something
// doesn't keep the app drawing 144 frames a second. Short animations stay
// animations; bind what loops to `phase`, `wave` or `swing`.
Timer {
    id: clock
    // One round, in milliseconds.
    property int period: 1200
    property int frameMs: 33
    // How far into the round it is, 0 to 1.
    property real phase: 0
    // There and back in one round, softly: 0, 1, 0.
    readonly property real wave: (1 - Math.cos(2 * Math.PI * phase)) / 2
    // Once across in one round, slow at both ends: 0 to 1, then again.
    readonly property real swing: (1 - Math.cos(Math.PI * phase)) / 2

    property double _since: 0

    interval: frameMs
    repeat: true
    onRunningChanged: {
        if (running)
            _since = Date.now()
        else
            phase = 0
    }
    onTriggered: phase = ((Date.now() - _since) % period) / period
    Component.onCompleted: if (running) _since = Date.now()
}
