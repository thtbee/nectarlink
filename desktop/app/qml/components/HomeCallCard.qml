// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Home's call card: the call in progress on the phone.
HomeCardFrame {
    id: callFrame
    required property Item home

    ownHeader: true
    available: PhoneCall.active && PhoneCall.device === home.deviceId
    restingNote: qsTranslate("HomePage", "Shows during a call")
    CallCard {
        width: parent.width
        height: visible ? implicitHeight : 0
        visible: callFrame.available
        bare: true
        padding: 0
    }
}
