// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Inline lightbox preview for notification images.
Sheet {
    id: imagePreviewSheet
    // The notification's picture (NotificationList's imageId).
    property string imageId: ""
    property string caption: ""
    cardWidth: 680

    function openFor(image, title) {
        imageId = image || ""
        caption = title || ""
        if (imageId.length > 0)
            open()
    }

    Column {
        width: parent.width
        spacing: 14
        Item {
            width: parent.width
            height: Math.max(previewHeaderTxt.height, closePreviewBtn.height)
            Txt {
                id: previewHeaderTxt
                anchors.left: parent.left
                anchors.right: closePreviewBtn.left
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                role: "headline"
                elide: Text.ElideRight
                text: imagePreviewSheet.caption.length > 0 ? imagePreviewSheet.caption : qsTr("Image preview")
            }
            IconButton {
                id: closePreviewBtn
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                iconPath: Icons.close
                label: qsTr("Close")
                onClicked: imagePreviewSheet.close()
            }
        }
        Rectangle {
            width: parent.width
            height: Math.min(480, Math.max(200, previewImg.status === Image.Ready
                ? width * previewImg.implicitHeight / Math.max(1, previewImg.implicitWidth)
                : 320))
            radius: Theme.radiusMd
            color: Theme.surfaceContainerHighest
            clip: true
            Image {
                id: previewImg
                autoTransform: true
                anchors.fill: parent
                anchors.margins: 8
                source: imagePreviewSheet.visible && imagePreviewSheet.imageId.length > 0
                    ? NotificationList.picture(imagePreviewSheet.imageId) : ""
                sourceSize: Qt.size(1360, 960)
                asynchronous: true
                fillMode: Image.PreserveAspectFit
                smooth: true
                mipmap: true
            }
        }
        Row {
            anchors.right: parent.right
            spacing: 8
            Button {
                variant: "tonal"
                iconPath: Icons.photo
                text: qsTr("Open externally")
                onClicked: NotificationList.openPicture(imagePreviewSheet.imageId)
            }
            Button {
                text: qsTr("Done")
                onClicked: imagePreviewSheet.close()
            }
        }
    }
}
