// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

// The words in the pill under a phone's battery ring on Home: only when
// there's something to say (charging, at a charging limit, low), never the
// level on its own. A phone with its own charging limits on (#1219) sends
// them, and the pill then says what to do at those levels, as the phone does.
QtObject {
    property int battery: -1
    property bool charging: false
    // On a charger, whether or not it's charging (a phone holding at its limit).
    property bool plugged: false
    // How long to full ("~40 min to full"), or "" when the phone doesn't say.
    property string chargeEta: ""
    // The phone's own limits, or -1 when it sent none.
    property int unplugAt: -1
    property int plugInAt: -1

    readonly property string text: {
        if (battery < 0)
            return ""
        const power = charging || plugged
        if (power && unplugAt > 0 && battery >= unplugAt)
            return qsTr("Unplug · %1%").arg(battery)
        if (charging)
            return chargeEta.length > 0 ? chargeEta : qsTr("Charging")
        if (plugInAt > 0)
            return !power && battery <= plugInAt ? qsTr("Low · %1%").arg(battery) : ""
        return battery <= 20 ? qsTr("Low") : ""
    }
}
