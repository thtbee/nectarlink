// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The Photos viewer's stage: the photo or video, zoom and the side arrows.
Item {
    id: stage
    required property Item page
    required property Item viewerBar

    property alias stageImage: stageImage
    anchors.top: viewerBar.bottom
    anchors.bottom: parent.bottom
    width: parent.width
    clip: true
    TapHandler {
        acceptedButtons: Qt.RightButton
        onTapped: (point) => page.showPhotoMenu(page.actionIds, null, stage,
                                                point.position.x, point.position.y)
    }
    readonly property bool zoomable: page.viewedItem !== null && !page.viewedItem.isVideo

    // Zoom (#587) and rotate (#1503), in ZoomImage: the wheel, a double click,
    // dragging, and 90° turns.
    ZoomImage {
        id: stageImage
        objectName: "stageImage"
        anchors.fill: parent
        zoomable: stage.zoomable
        // Each photo opens fitted.
        resetKey: page.viewerId
        // The full photo couldn't be shown here (HEIC, which Qt can't
        // read, from a phone app before 0.1.6, which sends no JPEG of
        // it, #559): the preview stays, and Open in Photos shows it.
        property bool fullFailed: false
        readonly property string fullUrl: page.viewedItem && !page.viewedItem.isVideo && page.viewedItem.fullUrl ? page.viewedItem.fullUrl : ""
        onFullUrlChanged: fullFailed = false
        source: {
            if (!page.viewedItem) return ""
            if (fullUrl.length > 0 && !fullFailed)
                return fullUrl
            return page.viewedItem.thumb || ""
        }
        onStatusChanged: if (status === Image.Error && fullUrl.length > 0 && source == fullUrl) fullFailed = true
    }

    Rectangle {
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 20
        anchors.horizontalCenter: parent.horizontalCenter
        visible: stageImage.fullFailed && page.viewedItem !== null && !page.viewedItem.isVideo
        width: Math.min(parent.width - 48, cannotShow.implicitWidth + 28)
        height: cannotShow.implicitHeight + 16
        radius: Theme.radiusMd
        color: Theme.surfaceContainerHigh
        Txt {
            id: cannotShow
            anchors.centerIn: parent
            width: Math.min(implicitWidth, parent.width - 28)
            role: "bodySmall"
            wrapMode: Text.WordWrap
            horizontalAlignment: Text.AlignHCenter
            text: qsTranslate("PhotosPage", "This photo can't be shown here at full size. Another app may open it.")
        }
    }

    // Loading badge while full-resolution photo is downloading in background.
    Rectangle {
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 20
        anchors.horizontalCenter: parent.horizontalCenter
        visible: page.viewedItem !== null
            && !page.viewedItem.isVideo
            && (!page.viewedItem.fullUrl || page.viewedItem.fullUrl.length === 0)
            && Photos.busyItem === page.viewedItem.id
        height: 32
        width: loadingRow.implicitWidth + 24
        radius: Theme.pill(height)
        color: Theme.surfaceContainerHigh
        border.width: Theme.graphite ? 1 : 0
        border.color: Theme.outlineVariant
        Row {
            id: loadingRow
            anchors.centerIn: parent
            spacing: 8
            Spinner { width: 14; height: 14; anchors.verticalCenter: parent.verticalCenter }
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                role: "caption"
                text: qsTranslate("PhotosPage", "Loading full resolution…")
            }
        }
    }

    // The video, once it's started; in full screen it's in that window.
    Loader {
        id: videoLoader
        objectName: "stageVideo"
        anchors.fill: parent
        active: page.videoStarted && !page.videoFullscreen
        sourceComponent: PhotosVideo {
            deviceName: page.deviceName
            onFullscreenToggled: page.videoFullscreen = true
            onOpenElsewhere: page.openViewedElsewhere()
        }
        onLoaded: item.forceActiveFocus()
    }
    function seekBy(ms) {
        if (videoLoader.item)
            videoLoader.item.seekBy(ms)
    }

    // Video play button overlay in viewer.
    Rectangle {
        id: playOverlayBtn
        anchors.centerIn: parent
        visible: page.viewedItem !== null && !!page.viewedItem.isVideo && !page.videoStarted
        readonly property bool busy: Photos.saving && page.viewedItem !== null && Photos.busyItem === page.viewedItem.id
        enabled: !Photos.saving
        width: 76; height: 76
        radius: 38
        color: Qt.rgba(0, 0, 0, 0.68)
        border.width: 2
        border.color: "#ffffff"
        opacity: enabled || busy ? 1 : 0.45
        scale: playTap.pressed && enabled ? Theme.pressScale : 1
        Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: qsTranslate("PhotosPage", "Play video")
        Accessible.onPressAction: if (playOverlayBtn.enabled) page.playViewed()
        Keys.onPressed: (event) => {
            if (playOverlayBtn.enabled
                && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space)) {
                page.playViewed()
                event.accepted = true
            }
        }
        Rectangle {
            anchors.fill: parent
            anchors.margins: -3
            radius: parent.radius + 3
            color: "transparent"
            border.width: 2
            border.color: Theme.primary
            visible: Theme.focusVisible(playOverlayBtn)
        }
        Icon {
            anchors.centerIn: parent
            visible: !playOverlayBtn.busy
            size: 32
            name: Icons.play
            filled: true
            opticalX: 1
            color: "#ffffff"
        }
        Spinner {
            anchors.centerIn: parent
            visible: playOverlayBtn.busy
            width: 28; height: 28
            color: "#ffffff"
        }
        HoverHandler { cursorShape: playOverlayBtn.enabled ? Qt.PointingHandCursor : Qt.ArrowCursor }
        TapHandler {
            id: playTap
            enabled: playOverlayBtn.enabled
            onTapped: page.playViewed()
        }
    }

    // Previous photo button (Left arrow).
    IconButton {
        anchors.left: parent.left
        anchors.leftMargin: 16
        anchors.verticalCenter: parent.verticalCenter
        width: 44; height: 44
        tonal: true
        visible: page.viewerStep(-1) >= 0
        iconPath: Icons.back
        label: qsTranslate("PhotosPage", "Previous photo")
        onClicked: page.stepViewer(-1)
    }

    // Next photo button (Right arrow).
    IconButton {
        anchors.right: parent.right
        anchors.rightMargin: 16
        anchors.verticalCenter: parent.verticalCenter
        width: 44; height: 44
        tonal: true
        visible: page.viewerStep(1) >= 0
        iconPath: Icons.chevronRight
        label: qsTranslate("PhotosPage", "Next photo")
        onClicked: page.stepViewer(1)
    }
}
