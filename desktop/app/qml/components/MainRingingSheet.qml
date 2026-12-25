// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Says the phone is ringing this PC, with a way to stop it.
Sheet {

    opened: Prompts.ringingFrom.length > 0
    dismissable: false
    cardWidth: 380
    Column {
        width: parent.width
        spacing: 16
        Avatar { anchors.horizontalCenter: parent.horizontalCenter; width: 56; height: 56; iconPath: Icons.ring; emphasized: true }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: qsTranslate("MainWindow", "%1 is ringing this PC").arg(Prompts.ringingFrom)
            role: "headline"
            wrapMode: Text.WordWrap
        }
        Button {
            anchors.horizontalCenter: parent.horizontalCenter
            text: qsTranslate("MainWindow", "Stop ringing")
            onClicked: Prompts.stopRinging()
        }
    }
}
