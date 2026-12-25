// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Asks whether a phone may play this PC's sound.
AskSheet {
    id: sheet

    askKey: Prompts.pcAudioPromptDeviceId.length > 0 ? String(Prompts.askId) : ""
    cardWidth: 460
    onRefused: Prompts.dismissPcAudioPrompt()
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
            text: qsTranslate("MainWindow", "Play this PC's sound on %1?").arg(Prompts.pcAudioPromptDeviceName)
            role: "headline"
            wrapMode: Text.WordWrap
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: qsTranslate("MainWindow", "%1 asked to play everything this PC plays, calls included, on itself.").arg(Prompts.pcAudioPromptDeviceName)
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
                onClicked: Prompts.dismissPcAudioPrompt()
            }
            Button {
                variant: "tonal"
                enabled: sheet.answerReady
                text: qsTranslate("MainWindow", "Allow for this device")
                onClicked: Prompts.allowPcAudioDevice(Prompts.pcAudioPromptDeviceId)
            }
            Button {
                enabled: sheet.answerReady
                text: qsTranslate("MainWindow", "Allow once")
                onClicked: Prompts.allowPcAudioOnce(Prompts.pcAudioPromptDeviceId)
            }
        }
    }
}
