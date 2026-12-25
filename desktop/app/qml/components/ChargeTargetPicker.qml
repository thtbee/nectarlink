// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The Full charge target for phone battery alerts: 75 to 100%, the levels a
// phone's own charging limit can be set to (#1219). A level saved before
// (anything from 50 to 100) shows as the nearest one here.
Segmented {
    id: picker
    property int target: 100
    readonly property var levels: [75, 80, 85, 90, 100]

    function nearest(level) {
        let best = levels[0]
        for (let i = 1; i < levels.length; i++) {
            if (Math.abs(levels[i] - level) < Math.abs(best - level))
                best = levels[i]
        }
        return best
    }

    options: levels.map(v => ({ value: v, label: qsTr("%1%").arg(v) }))
    value: String(nearest(target))
}
