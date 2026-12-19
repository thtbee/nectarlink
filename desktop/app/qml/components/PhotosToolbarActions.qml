// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// The right side of the Photos toolbar: the camera, scan and Select actions.
Row {
    id: normalRightRow
    required property Item page
    required property Item gridPane
    required property FolderDialog defaultFolderPicker

    anchors.right: parent.right
    anchors.rightMargin: 16
    anchors.verticalCenter: parent.verticalCenter
    spacing: 8
    visible: page.selectedCount === 0 && !page.selectMode

    Txt {
        anchors.verticalCenter: parent.verticalCenter
        visible: AppController.continuityCameraBusy
        role: "caption"
        muted: true
        text: AppController.continuityCameraStatus
    }

    Button {
        anchors.verticalCenter: parent.verticalCenter
        visible: AppController.continuityCameraBusy
        variant: "outline"
        size: "sm"
        iconPath: Icons.close
        text: qsTranslate("PhotosPage", "Cancel")
        onClicked: AppController.cancelContinuityCamera()
    }

    Button {
        anchors.verticalCenter: parent.verticalCenter
        visible: !AppController.continuityCameraBusy
        variant: "tonal"
        size: "sm"
        iconPath: Icons.camera
        text: gridPane.compactBar ? qsTranslate("PhotosPage", "Photo") : qsTranslate("PhotosPage", "Take photo")
        onClicked: AppController.startContinuityCamera("photo")
    }

    Button {
        anchors.verticalCenter: parent.verticalCenter
        visible: !AppController.continuityCameraBusy
        variant: "tonal"
        size: "sm"
        iconPath: Icons.scan
        text: gridPane.compactBar ? qsTranslate("PhotosPage", "Scan") : qsTranslate("PhotosPage", "Scan document")
        onClicked: AppController.startContinuityCamera("scan")
    }

    Chip {
        anchors.verticalCenter: parent.verticalCenter
        visible: Photos.count > 0
        iconPath: Icons.folder
        interactive: true
        text: {
            const f = Photos.saveFolder || ""
            if (!gridPane.compactBar) return f
            const parts = f.split(/[\\/]/)
            return parts.length > 0 && parts[parts.length - 1].length > 0
                ? parts[parts.length - 1] : f
        }
        onClicked: defaultFolderPicker.open()
    }

    Button {
        anchors.verticalCenter: parent.verticalCenter
        visible: Photos.count > 0
        variant: "tonal"
        size: "sm"
        iconPath: Icons.check
        text: qsTranslate("PhotosPage", "Select")
        onClicked: page.selectMode = true
    }
}
