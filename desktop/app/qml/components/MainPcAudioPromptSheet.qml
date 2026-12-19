// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Asks whether a phone may play this PC's sound.
Sheet {

    opened: AppController.pcAudioPromptDeviceId.length > 0
    cardWidth: 460
    onOpenedChanged: {
        if (!opened && AppController.pcAudioPromptDeviceId.length > 0)
            AppController.dismissPcAudioPrompt()
    }
    Column {
        width: parent.width
        spacing: 16
        Avatar {
            anchors.horizontalCenter: parent.horizontalCenter
            width: 56; height: 56
            iconPath: Icons.speaker
            emphasized: true
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: qsTranslate("MainWindow", "Play this PC's sound on %1?").arg(AppController.pcAudioPromptDeviceName)
            role: "headline"
            wrapMode: Text.WordWrap
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: qsTranslate("MainWindow", "%1 asked to play everything this PC plays, calls included, on itself.").arg(AppController.pcAudioPromptDeviceName)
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
                onClicked: AppController.dismissPcAudioPrompt()
            }
            Button {
                variant: "tonal"
                text: qsTranslate("MainWindow", "Allow")
                onClicked: AppController.allowPcAudioOnce(AppController.pcAudioPromptDeviceId)
            }
            Button {
                text: qsTranslate("MainWindow", "Allow for this device")
                onClicked: AppController.allowPcAudioDevice(AppController.pcAudioPromptDeviceId)
            }
        }
    }
}
