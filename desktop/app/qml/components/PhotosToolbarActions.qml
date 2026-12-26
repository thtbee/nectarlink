// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The right side of the Photos toolbar: the camera, scan and Select actions.
Row {
    id: normalRightRow
    required property Item page
    required property Item gridPane
    required property FolderPicker defaultFolderPicker
    // The album's name on the other side, which goes before the folder's path.
    property real titleWidth: 0
    readonly property string saveFolder: Photos.saveFolder || ""
    readonly property string saveFolderName: {
        const parts = saveFolder.split(/[\\/]/)
        return parts[parts.length - 1] || saveFolder
    }
    // The whole path where it fits beside the name, else the folder alone.
    readonly property bool showsPath: !gridPane.compactBar
        && titleWidth + takeButton.width + scanButton.width + pathMeasure.implicitWidth + selectButton.width
            + spacing * 3 + 48 <= gridPane.width

    anchors.verticalCenter: parent.verticalCenter
    spacing: 8
    visible: page.selectedCount === 0 && !page.selectMode

    Txt {
        anchors.verticalCenter: parent.verticalCenter
        visible: HomeDiscovery.continuityCameraBusy
        role: "caption"
        muted: true
        text: HomeDiscovery.continuityCameraStatus
    }

    Button {
        anchors.verticalCenter: parent.verticalCenter
        visible: HomeDiscovery.continuityCameraBusy
        variant: "outline"
        size: "sm"
        iconPath: Icons.close
        text: qsTranslate("PhotosPage", "Cancel")
        onClicked: HomeDiscovery.cancelContinuityCamera()
    }

    Button {
        anchors.verticalCenter: parent.verticalCenter
        id: takeButton
        visible: !HomeDiscovery.continuityCameraBusy
        variant: "tonal"
        size: "sm"
        iconPath: Icons.camera
        text: gridPane.compactBar ? qsTranslate("PhotosPage", "Photo") : qsTranslate("PhotosPage", "Take photo")
        onClicked: HomeDiscovery.startContinuityCamera("photo")
    }

    Button {
        anchors.verticalCenter: parent.verticalCenter
        id: scanButton
        visible: !HomeDiscovery.continuityCameraBusy
        variant: "tonal"
        size: "sm"
        iconPath: Icons.scan
        text: gridPane.compactBar ? qsTranslate("PhotosPage", "Scan") : qsTranslate("PhotosPage", "Scan document")
        onClicked: HomeDiscovery.startContinuityCamera("scan")
    }

    Chip {
        anchors.verticalCenter: parent.verticalCenter
        visible: Photos.count > 0
        raised: true
        verbatim: true
        Accessible.name: qsTranslate("PhotosPage", "Photos are saved in %1").arg(Photos.saveFolder || "")
        iconPath: Icons.folder
        interactive: true
        text: normalRightRow.showsPath ? normalRightRow.saveFolder : normalRightRow.saveFolderName
        onClicked: defaultFolderPicker.open()

        // As wide as the chip with the whole path. See-through, not hidden:
        // a hidden chip doesn't count its icon.
        Chip {
            id: pathMeasure
            opacity: 0
            enabled: false
            Accessible.ignored: true
            verbatim: true
            iconPath: Icons.folder
            text: normalRightRow.saveFolder
        }
    }

    Button {
        anchors.verticalCenter: parent.verticalCenter
        id: selectButton
        visible: Photos.count > 0
        variant: "tonal"
        size: "sm"
        iconPath: Icons.check
        text: qsTranslate("PhotosPage", "Select")
        onClicked: page.selectMode = true
    }
}
