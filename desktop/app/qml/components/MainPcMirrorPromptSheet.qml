// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Asks whether a phone, or another PC, may view this PC's screen or webcam.
AskSheet {
    id: sheet

    askKey: Prompts.pcMirrorPromptDeviceId.length > 0 ? String(Prompts.askId) : ""
    // Room for the three answers next to each other in any language.
    cardWidth: Math.max(460, answers.width + 48)
    // Another PC's mouse and keyboard, as switched on in this question: off for each.
    property bool control: false
    onAskKeyChanged: control = false
    function allow(always) {
        if (Prompts.pcMirrorPromptPc)
            Prompts.allowPcScreen(Prompts.pcMirrorPromptDeviceId, always, control)
        else if (always)
            Prompts.allowPcMirrorDevice(Prompts.pcMirrorPromptDeviceId, Prompts.pcMirrorPromptCamera)
        else
            Prompts.allowPcMirrorOnce(Prompts.pcMirrorPromptDeviceId, Prompts.pcMirrorPromptCamera)
    }
    onRefused: Prompts.dismissPcMirrorPrompt()
    Column {
        width: parent.width
        spacing: 16
        Avatar {
            anchors.horizontalCenter: parent.horizontalCenter
            width: 56; height: 56
            iconPath: Prompts.pcMirrorPromptCamera ? Icons.video : Prompts.pcMirrorPromptPc ? Icons.desktop : Icons.mirror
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
                : Prompts.pcMirrorPromptPc
                ? (Prompts.pcMirrorPromptMonitor ? qsTranslate("MainWindow", "It wants to use it as a monitor.") + " " : "")
                    + qsTranslate("MainWindow", "It can also play this PC's sound, calls included.")
                    + (Prompts.pcMirrorPromptControl === "on"
                       ? " " + qsTranslate("App", "It can use the mouse and keyboard too.") : "")
                : qsTranslate("MainWindow", "%1 wants to view this PC's screen. It can also play this PC's sound, calls included. Control needs Remote mouse, keyboard and Deck in Settings.").arg(Prompts.pcMirrorPromptDeviceName)
            role: "body"
            muted: true
            wrapMode: Text.WordWrap
        }
        ListRow {
            objectName: "pcScreenControl"
            width: parent.width
            visible: Prompts.pcMirrorPromptPc && Prompts.pcMirrorPromptControl === "ask"
            title: qsTranslate("MainWindow", "Mouse and keyboard too")
            description: qsTranslate("MainWindow", "It can then do anything you can do here.")
            Toggle {
                label: qsTranslate("MainWindow", "Mouse and keyboard too")
                checked: sheet.control
                onToggled: (on) => sheet.control = on
            }
        }
        Row {
            id: answers
            anchors.right: parent.right
            spacing: 10
            Button {
                variant: "text"
                text: qsTranslate("MainWindow", "Not now")
                onClicked: Prompts.dismissPcMirrorPrompt()
            }
            Button {
                variant: "tonal"
                enabled: sheet.answerReady
                text: qsTranslate("MainWindow", "Allow for this device")
                onClicked: sheet.allow(true)
            }
            Button {
                enabled: sheet.answerReady
                text: qsTranslate("MainWindow", "Allow once")
                onClicked: sheet.allow(false)
            }
        }
    }
}
