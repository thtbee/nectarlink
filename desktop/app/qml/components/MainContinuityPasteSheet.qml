// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Asks whether to paste the photo from the phone, now on the clipboard, into the
// active window.
Sheet {

    opened: AppController.continuityPastePromptVisible
    cardWidth: 440
    onOpenedChanged: {
        if (!opened && AppController.continuityPastePromptVisible)
            AppController.dismissContinuityPaste()
    }
    Column {
        width: parent.width
        spacing: 16
        Avatar {
            anchors.horizontalCenter: parent.horizontalCenter
            width: 56; height: 56
            iconPath: Icons.camera
            emphasized: true
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: AppController.continuityPastePromptTitle.length > 0
                ? AppController.continuityPastePromptTitle
                : qsTranslate("MainWindow", "Photo ready on clipboard")
            role: "headline"
            wrapMode: Text.WordWrap
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: AppController.continuityPastePromptBody
            role: "body"
            muted: true
            wrapMode: Text.WordWrap
        }
        Row {
            anchors.right: parent.right
            spacing: 10
            Button {
                variant: "text"
                text: qsTranslate("MainWindow", "Keep on clipboard")
                onClicked: AppController.dismissContinuityPaste()
            }
            Button {
                text: qsTranslate("MainWindow", "Paste into active window")
                onClicked: AppController.confirmContinuityPaste()
            }
        }
    }
}
