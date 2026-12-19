// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Asks whether a phone may view this PC's screen or webcam.
Sheet {

    opened: AppController.pcMirrorPromptDeviceId.length > 0
    cardWidth: 460
    onOpenedChanged: {
        if (!opened && AppController.pcMirrorPromptDeviceId.length > 0)
            AppController.dismissPcMirrorPrompt()
    }
    Column {
        width: parent.width
        spacing: 16
        Avatar {
            anchors.horizontalCenter: parent.horizontalCenter
            width: 56; height: 56
            iconPath: AppController.pcMirrorPromptCamera ? Icons.video : Icons.mirror
            emphasized: true
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: AppController.pcMirrorPromptCamera
                ? qsTranslate("MainWindow", "Allow %1 to view this PC's webcam?").arg(AppController.pcMirrorPromptDeviceName)
                : qsTranslate("MainWindow", "Allow %1 to view this PC's screen?").arg(AppController.pcMirrorPromptDeviceName)
            role: "headline"
            wrapMode: Text.WordWrap
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: AppController.pcMirrorPromptCamera
                ? qsTranslate("MainWindow", "%1 wants to see the video from this PC's webcam. It can only watch: no sound, no control.").arg(AppController.pcMirrorPromptDeviceName)
                : qsTranslate("MainWindow", "%1 wants to view this PC's screen. Control needs Remote mouse, keyboard & Deck in Settings.").arg(AppController.pcMirrorPromptDeviceName)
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
                onClicked: AppController.dismissPcMirrorPrompt()
            }
            Button {
                variant: "tonal"
                text: qsTranslate("MainWindow", "Allow")
                onClicked: AppController.allowPcMirrorOnce(AppController.pcMirrorPromptDeviceId)
            }
            Button {
                text: qsTranslate("MainWindow", "Allow for this device")
                onClicked: AppController.allowPcMirrorDevice(AppController.pcMirrorPromptDeviceId)
            }
        }
    }
}
