// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Asks whether a phone may view this PC's screen or webcam.
Sheet {

    opened: Prompts.pcMirrorPromptDeviceId.length > 0
    cardWidth: 460
    onOpenedChanged: {
        if (!opened && Prompts.pcMirrorPromptDeviceId.length > 0)
            Prompts.dismissPcMirrorPrompt()
    }
    Column {
        width: parent.width
        spacing: 16
        Avatar {
            anchors.horizontalCenter: parent.horizontalCenter
            width: 56; height: 56
            iconPath: Prompts.pcMirrorPromptCamera ? Icons.video : Icons.mirror
            emphasized: true
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: Prompts.pcMirrorPromptCamera
                ? qsTranslate("MainWindow", "Allow %1 to view this PC's webcam?").arg(Prompts.pcMirrorPromptDeviceName)
                : qsTranslate("MainWindow", "Allow %1 to view this PC's screen?").arg(Prompts.pcMirrorPromptDeviceName)
            role: "headline"
            wrapMode: Text.WordWrap
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: Prompts.pcMirrorPromptCamera
                ? qsTranslate("MainWindow", "%1 wants to see the video from this PC's webcam. It can only watch: no sound, no control.").arg(Prompts.pcMirrorPromptDeviceName)
                : qsTranslate("MainWindow", "%1 wants to view this PC's screen. Control needs Remote mouse, keyboard & Deck in Settings.").arg(Prompts.pcMirrorPromptDeviceName)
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
                onClicked: Prompts.dismissPcMirrorPrompt()
            }
            Button {
                variant: "tonal"
                text: qsTranslate("MainWindow", "Allow")
                onClicked: Prompts.allowPcMirrorOnce(Prompts.pcMirrorPromptDeviceId)
            }
            Button {
                text: qsTranslate("MainWindow", "Allow for this device")
                onClicked: Prompts.allowPcMirrorDevice(Prompts.pcMirrorPromptDeviceId)
            }
        }
    }
}
