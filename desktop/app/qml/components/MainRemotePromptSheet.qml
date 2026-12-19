// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Asks whether a phone may use this PC's mouse and keyboard.
Sheet {

    opened: AppController.remotePromptDeviceId.length > 0
    cardWidth: 420
    onOpenedChanged: {
        if (!opened && AppController.remotePromptDeviceId.length > 0)
            AppController.dismissRemotePrompt()
    }
    Column {
        width: parent.width
        spacing: 16
        Avatar {
            anchors.horizontalCenter: parent.horizontalCenter
            width: 56; height: 56
            iconPath: Icons.phone
            emphasized: true
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: qsTranslate("MainWindow", "Allow %1 to control this PC?").arg(AppController.remotePromptDeviceName)
            role: "headline"
            wrapMode: Text.WordWrap
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: qsTranslate("MainWindow", "%1 wants to use this PC's mouse and keyboard. You can change this in Settings.").arg(AppController.remotePromptDeviceName)
            role: "body"
            muted: true
            wrapMode: Text.WordWrap
        }
        Row {
            anchors.right: parent.right
            spacing: 10
            Button {
                variant: "text"
                text: qsTranslate("MainWindow", "Not now")
                onClicked: AppController.dismissRemotePrompt()
            }
            Button {
                text: qsTranslate("MainWindow", "Allow")
                onClicked: AppController.allowRemoteInput(AppController.remotePromptDeviceId)
            }
        }
    }
}
