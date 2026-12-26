// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The Messages lightbox for an MMS picture.
Sheet {
    id: msgImagePreviewSheet
    required property FilePicker saveImageDialog

    objectName: "imageSheet"
    property string imageUrl: ""
    cardWidth: 680
    function openFor(url) {
        imageUrl = url || ""
        if (imageUrl.length > 0)
            open()
    }
    Column {
        width: parent.width
        spacing: 14
        Item {
            width: parent.width
            height: Math.max(msgPreviewTitle.height, closeMsgPreviewBtn.height)
            Txt {
                id: msgPreviewTitle
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                role: "headline"
                text: qsTranslate("MessagesPage", "Image attachment")
            }
            IconButton {
                id: closeMsgPreviewBtn
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                iconPath: Icons.close
                label: qsTranslate("MessagesPage", "Close")
                onClicked: msgImagePreviewSheet.close()
            }
        }
        Rectangle {
            width: parent.width
            height: Math.min(480, Math.max(200, msgPreviewImg.status === Image.Ready
                ? width * msgPreviewImg.implicitHeight / Math.max(1, msgPreviewImg.implicitWidth)
                : 320))
            radius: Theme.radiusMd
            color: Theme.surfaceContainerHighest
            clip: true
            Image {
                id: msgPreviewImg
                autoTransform: true
                anchors.fill: parent
                anchors.margins: 8
                source: msgImagePreviewSheet.visible ? msgImagePreviewSheet.imageUrl : ""
                sourceSize: Qt.size(1360, 960)
                asynchronous: true
                fillMode: Image.PreserveAspectFit
                smooth: true
                mipmap: true
            }
        }
        // Right to left: Done is the last, at the right.
        Flow {
            width: parent.width
            layoutDirection: Qt.RightToLeft
            spacing: 8
            Button {
                text: qsTranslate("MessagesPage", "Done")
                onClicked: msgImagePreviewSheet.close()
            }
            Button {
                variant: "tonal"
                iconPath: Icons.photo
                text: qsTranslate("MessagesPage", "Open externally")
                onClicked: Qt.openUrlExternally(msgImagePreviewSheet.imageUrl)
            }
            // The system's share sheet: on Windows and on a Mac.
            Button {
                objectName: "shareImage"
                visible: Qt.platform.os === "windows" || Qt.platform.os === "osx"
                variant: "tonal"
                iconPath: Icons.share
                text: qsTranslate("MessagesPage", "Share")
                onClicked: Messages.shareImage(msgImagePreviewSheet.imageUrl)
            }
            Button {
                objectName: "saveImage"
                variant: "tonal"
                iconPath: Icons.download
                text: qsTranslate("MessagesPage", "Save as…")
                onClicked: {
                    saveImageDialog.selectedFile = Messages.imageSaveSuggestion(msgImagePreviewSheet.imageUrl)
                    saveImageDialog.open()
                }
            }
            Button {
                objectName: "copyImage"
                variant: "tonal"
                iconPath: Icons.copy
                text: qsTranslate("MessagesPage", "Copy image")
                onClicked: Messages.copyImage(msgImagePreviewSheet.imageUrl)
            }
        }
    }
}
