// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A file, photo or recording in the chat with a device (#698), on the side
// of whoever sent it, with its name and size. A picture on this PC shows
// large and opens in the chat's viewer; a video shows a play button and
// plays in its app (#766). Anything else shows a thumbnail or an icon and
// opens in its app (or shows in its folder). Open, Show in folder and Remove
// from chat sit beside it while it's hovered or one of them has focus.
//
// One that still has to go looks the same and says so, with Cancel beside it.
// Several files sent together are listed under it until they start going,
// each with a Cancel of its own.
Item {
    id: attachment
    property string title
    // "file", "photo" or "recording".
    property string kind: "file"
    // The size in words ("" when it isn't known).
    property string size
    property string thumbUrl
    property bool mine: false
    // Unix seconds.
    property real timestamp: 0
    // The day, above the first item of a day ("" for none).
    property string dayLabel: ""
    property bool canOpen: false
    property bool canShowInFolder: false
    // "image" or "video" when it's one file on this PC the chat shows in place, else "".
    property string media: ""
    // The file itself, for a picture shown in place.
    property string mediaUrl: ""
    // While it's in the send queue: "waiting", "sending", "paused" or "failed". Else "".
    property string queueState: ""
    // How much of it went, 0 to 1.
    property real progress: 0
    // Why it failed.
    property string reason: ""
    // The names of the files that can be cancelled one by one, as JSON, and how many
    // files there are in all (a long list comes in parts).
    property string files: "[]"
    property int fileCount: 0
    signal viewRequested
    signal openRequested
    signal showInFolderRequested
    signal removeRequested
    signal cancelRequested
    signal cancelFileRequested(int index, string name)
    signal retryRequested
    signal resumeRequested
    signal menuRequested(Item source, real x, real y)

    readonly property real maxWidth: Math.min(width * 0.72, 420)
    readonly property bool hasThumb: thumbUrl.length > 0 && thumb.status === Image.Ready
    // A picture that can't be drawn shows as a file.
    readonly property bool isPicture: media === "image" && mediaUrl.length > 0 && picture.status !== Image.Error
    readonly property bool isVideo: media === "video"
    readonly property bool inPlace: isPicture || isVideo
    readonly property real previewWidth: Math.max(0, Math.min(maxWidth - 8, 300))
    // A picture keeps its shape, within reason; a video's tile is 16:9.
    readonly property real previewHeight: {
        if (isVideo)
            return Math.round(previewWidth * 9 / 16)
        if (picture.status !== Image.Ready || picture.implicitImageWidth <= 0)
            return Math.round(previewWidth * 3 / 4)
        const h = previewWidth * picture.implicitImageHeight / picture.implicitImageWidth
        return Math.round(Math.max(previewWidth * 0.4, Math.min(h, 340)))
    }
    readonly property bool queued: queueState.length > 0
    readonly property bool failed: queueState === "failed"
    readonly property bool motion: !Theme.reduceMotion && visible
    // The files listed, and how many of them show: a few, and more when asked.
    readonly property var fileNames: { try { return JSON.parse(files) } catch (e) { return [] } }
    readonly property int fewFiles: 3
    property int filesShown: fewFiles
    // Its file isn't on this PC (any more).
    readonly property bool gone: !canOpen && !canShowInFolder && !queued
    readonly property string queueText: failed ? reason
        : queueState === "sending" ? qsTr("Sending")
        : queueState === "paused" ? qsTr("Paused")
        : queueState === "waiting" ? qsTr("Waiting to send")
        : ""
    readonly property string sizeText: queued
        ? (failed ? (reason.length > 0 ? reason : qsTr("Not sent"))
            : size.length > 0 ? size + " · " + queueText : queueText)
        : gone
        ? (size.length > 0 ? qsTr("%1 · Moved or deleted").arg(size) : qsTr("Moved or deleted"))
        : size
    // A finger doesn't hover: its first tap beside the bubble shows the
    // buttons for a while, rather than press one nobody can see.
    property bool tapped: false
    Timer { interval: 4000; running: attachment.tapped; onTriggered: attachment.tapped = false }
    readonly property bool showActions: queued || hover.hovered || tapped || bubble.activeFocus || openButton.activeFocus
                                        || folderButton.activeFocus || removeButton.activeFocus
    readonly property string timeText: new Date(timestamp * 1000).toLocaleTimeString(Qt.locale(), Locale.ShortFormat)

    implicitHeight: day.height + bubble.height + fileList.height + meta.height + 7
    height: implicitHeight

    function iconFor(kind, title) {
        if (kind === "photo") return Icons.photo
        if (kind === "recording") return Icons.mic
        const t = (title || "").toLowerCase()
        if (/\.(jpg|jpeg|png|webp|gif|bmp|heic|svg)$/.test(t)) return Icons.photo
        if (/\.(mp4|mkv|mov|webm|avi)$/.test(t)) return Icons.video
        if (/\.(mp3|m4a|wav|flac|ogg|opus|aac)$/.test(t)) return Icons.music
        return Icons.file
    }

    // A click: a picture opens in the viewer; anything else opens in its app,
    // or shows in its folder when it can't be opened.
    function activate() {
        if (isPicture)
            viewRequested()
        else if (canOpen)
            openRequested()
        else if (canShowInFolder)
            showInFolderRequested()
    }

    HoverHandler { id: hover }

    Item {
        id: day
        width: parent.width
        height: attachment.dayLabel.length > 0 ? dayText.implicitHeight + 20 : 0
        visible: attachment.dayLabel.length > 0
        Txt {
            id: dayText
            y: 8
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            role: "label"
            muted: true
            text: attachment.dayLabel
        }
    }

    Rectangle {
        id: bubble
        objectName: "bubble"
        anchors.top: day.bottom
        anchors.right: attachment.mine ? parent.right : undefined
        anchors.left: attachment.mine ? undefined : parent.left
        anchors.leftMargin: 24
        anchors.rightMargin: 24
        width: attachment.inPlace
            ? attachment.previewWidth + 8
            : Math.min(Math.max(nameText.implicitWidth, sizeLabel.implicitWidth) + leading.width + 34,
                       attachment.maxWidth)
        height: attachment.inPlace
            ? preview.height + caption.implicitHeight + 18
            : leading.height + 16
        radius: 18
        color: attachment.mine ? Theme.primaryContainer : Theme.pageFill(Theme.surfaceContainerHigh)
        border.width: Theme.focusVisible(bubble) ? 2 : (Theme.graphite ? 1 : 0)
        border.color: Theme.focusVisible(bubble) ? Theme.primary : Theme.outlineVariant
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: attachment.title
        Accessible.description: {
            const parts = []
            if (attachment.isPicture)
                parts.push(qsTr("Picture"))
            else if (attachment.isVideo)
                parts.push(qsTr("Video"))
            if (attachment.sizeText.length > 0)
                parts.push(attachment.sizeText)
            parts.push(attachment.timeText)
            return parts.join(", ")
        }
        Accessible.onPressAction: attachment.activate()
        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                attachment.activate()
                event.accepted = true
            }
        }

        HoverHandler {
            cursorShape: attachment.canOpen || attachment.canShowInFolder ? Qt.PointingHandCursor : Qt.ArrowCursor
        }
        TapHandler { onTapped: attachment.activate() }

        // A picture or video, large.
        Item {
            id: preview
            anchors.left: parent.left
            anchors.leftMargin: 4
            y: 4
            visible: attachment.inPlace
            width: attachment.previewWidth
            height: attachment.inPlace ? attachment.previewHeight : 0

            RoundedImage {
                id: picture
                objectName: "picture"
                anchors.fill: parent
                visible: attachment.isPicture
                radius: 14
                source: attachment.media === "image" ? attachment.mediaUrl : ""
                // About twice the size shown: sharp on high-density screens.
                sourceSize: Qt.size(600, 680)
                fillMode: Image.PreserveAspectCrop
            }
            Rectangle {
                anchors.fill: parent
                visible: attachment.isPicture && picture.status !== Image.Ready
                radius: 14
                color: attachment.mine ? Theme.surfaceContainerLow : Theme.surfaceContainerHighest
            }
            Rectangle {
                objectName: "videoTile"
                anchors.fill: parent
                visible: attachment.isVideo
                radius: 14
                color: attachment.mine ? Theme.surfaceContainerLow : Theme.surfaceContainerHighest
                Rectangle {
                    objectName: "playBadge"
                    anchors.centerIn: parent
                    width: 56; height: 56
                    radius: 28
                    color: Qt.rgba(0, 0, 0, 0.6)
                    Icon {
                        anchors.centerIn: parent
                        size: Theme.iconLg
                        name: Icons.play
                        filled: true
                        opticalX: 1
                        color: "#ffffff"
                    }
                }
                Icon {
                    anchors.left: parent.left
                    anchors.bottom: parent.bottom
                    anchors.margins: 12
                    size: 20
                    name: Icons.video
                    color: Theme.surfaceContentVariant
                }
            }
        }

        // The image itself, or what kind of file it is.
        Item {
            id: leading
            anchors.left: parent.left
            anchors.leftMargin: 8
            anchors.verticalCenter: parent.verticalCenter
            visible: !attachment.inPlace
            width: attachment.inPlace ? 0 : 48
            height: 48

            RoundedImage {
                id: thumb
                objectName: "thumb"
                anchors.fill: parent
                visible: attachment.hasThumb
                radius: 12
                source: attachment.inPlace ? "" : attachment.thumbUrl
                sourceSize: Qt.size(96, 96)
                fillMode: Image.PreserveAspectCrop
            }
            Rectangle {
                objectName: "fileIcon"
                anchors.fill: parent
                visible: !attachment.hasThumb
                radius: 12
                color: attachment.mine ? Theme.surfaceContainerLow : Theme.surfaceContainerHighest
                Icon {
                    anchors.centerIn: parent
                    size: 24
                    name: attachment.iconFor(attachment.kind, attachment.title)
                    color: Theme.primary
                }
            }
        }

        Column {
            id: caption
            anchors.left: attachment.inPlace ? parent.left : leading.right
            anchors.leftMargin: attachment.inPlace ? 12 : 10
            anchors.right: parent.right
            anchors.rightMargin: attachment.inPlace ? 12 : 16
            anchors.verticalCenter: attachment.inPlace ? undefined : parent.verticalCenter
            anchors.top: attachment.inPlace ? preview.bottom : undefined
            anchors.topMargin: 6
            spacing: 2
            Txt {
                id: nameText
                objectName: "name"
                width: parent.width
                role: "body"
                weight: 600
                elide: Text.ElideMiddle
                maximumLineCount: 1
                color: attachment.mine ? Theme.primaryContainerContent : Theme.surfaceContent
                text: attachment.title
            }
            Txt {
                id: sizeLabel
                objectName: "size"
                width: parent.width
                visible: text.length > 0
                role: "bodySmall"
                elide: Text.ElideRight
                color: attachment.failed ? Theme.error
                    : attachment.mine ? Theme.primaryContainerContent : Theme.surfaceContentVariant
                opacity: attachment.mine && !attachment.failed ? 0.8 : 1
                text: attachment.sizeText
            }
        }

        // How far it is, along the bubble's bottom, where it takes no room.
        Rectangle {
            objectName: "progressTrack"
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.leftMargin: 16
            anchors.rightMargin: 16
            anchors.bottomMargin: 3
            height: 3
            radius: 1.5
            visible: opacity > 0
            opacity: attachment.queueState === "sending" || attachment.queueState === "paused" ? 1 : 0
            Behavior on opacity { enabled: attachment.motion; NumberAnimation { duration: Theme.fadeFast } }
            color: Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.2)
            Accessible.role: Accessible.ProgressBar
            Accessible.name: attachment.title
            Accessible.description: Format.percent(Math.floor(attachment.progress * 100))
            Rectangle {
                objectName: "progressFill"
                anchors.left: parent.left
                height: parent.height
                radius: parent.radius
                width: parent.width * Math.max(0, Math.min(1, attachment.progress))
                color: Theme.primary
                Behavior on width { enabled: attachment.motion; NumberAnimation { duration: 260 } }
            }
        }
    }

    // The files of a send that waits, each to cancel alone. It folds away once they go.
    Item {
        id: fileList
        objectName: "fileList"
        anchors.top: bubble.bottom
        anchors.right: attachment.mine ? bubble.right : undefined
        anchors.left: attachment.mine ? undefined : bubble.left
        width: Math.min(attachment.maxWidth, 300)
        height: attachment.fileNames.length > 0 ? listColumn.height + 4 : 0
        visible: height > 0
        clip: true
        Behavior on height { enabled: attachment.motion; NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
        Column {
            id: listColumn
            width: parent.width
            topPadding: 4
            Repeater {
                model: attachment.fileNames.slice(0, attachment.filesShown)
                delegate: Item {
                    id: fileRow
                    required property int index
                    required property string modelData
                    width: listColumn.width
                    height: 32
                    Txt {
                        anchors.left: parent.left
                        anchors.leftMargin: 14
                        anchors.right: cancelFile.left
                        anchors.rightMargin: 6
                        anchors.verticalCenter: parent.verticalCenter
                        role: "bodySmall"
                        elide: Text.ElideMiddle
                        maximumLineCount: 1
                        textFormat: Text.PlainText
                        text: fileRow.modelData
                    }
                    IconButton {
                        id: cancelFile
                        objectName: "cancelFile" + fileRow.index
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        compact: true
                        iconSize: 16
                        iconPath: Icons.close
                        label: qsTr("Cancel %1").arg(fileRow.modelData)
                        onClicked: attachment.cancelFileRequested(fileRow.index, fileRow.modelData)
                    }
                }
            }
            Button {
                objectName: "moreFiles"
                visible: attachment.fileNames.length > attachment.filesShown
                variant: "text"
                size: "sm"
                text: qsTr("Show more")
                onClicked: attachment.filesShown += 20
            }
            Txt {
                objectName: "unlistedFiles"
                x: 14
                visible: attachment.fileCount > attachment.fileNames.length
                    && attachment.fileNames.length <= attachment.filesShown
                role: "bodySmall"
                muted: true
                text: qsTr("and %1 more").arg(attachment.fileCount - attachment.fileNames.length)
            }
        }
    }

    Txt {
        id: meta
        anchors.top: fileList.bottom
        anchors.topMargin: 3
        anchors.right: attachment.mine ? bubble.right : undefined
        anchors.left: attachment.mine ? undefined : bubble.left
        anchors.leftMargin: 6
        anchors.rightMargin: 6
        role: "bodySmall"
        size: 11
        color: Theme.surfaceContentVariant
        text: attachment.timeText
    }

    // Right-click, or press and hold on a touch screen, opens the menu,
    // leaving left-clicks for opening the attachment.
    Item {
        id: pointer
        anchors.fill: parent
        anchors.topMargin: day.height
        z: 1
        TapHandler {
            acceptedButtons: Qt.RightButton
            onTapped: (point) => attachment.menuRequested(pointer, point.position.x, point.position.y)
        }
        TapHandler {
            acceptedDevices: PointerDevice.TouchScreen
            onLongPressed: attachment.menuRequested(pointer, point.position.x, point.position.y)
        }
    }

    MouseArea {
        objectName: "actionsCover"
        anchors.fill: actions
        z: 3
        enabled: !attachment.showActions
        onPressed: attachment.tapped = true
    }
    Row {
        id: actions
        objectName: "actions"
        z: 2
        anchors.verticalCenter: bubble.verticalCenter
        anchors.right: attachment.mine ? bubble.left : undefined
        anchors.left: attachment.mine ? undefined : bubble.right
        anchors.margins: 4
        spacing: 2
        opacity: attachment.showActions ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
        IconButton {
            id: openButton
            objectName: "openButton"
            width: 32; height: 32
            visible: attachment.canOpen && !attachment.queued
            iconPath: Icons.openExternal
            label: qsTr("Open")
            onClicked: attachment.openRequested()
        }
        IconButton {
            id: folderButton
            objectName: "folderButton"
            width: 32; height: 32
            visible: attachment.canShowInFolder && !attachment.queued
            iconPath: Icons.folder
            label: qsTr("Show in folder")
            onClicked: attachment.showInFolderRequested()
        }
        IconButton {
            objectName: "retryButton"
            width: 32; height: 32
            visible: attachment.failed
            iconPath: Icons.refresh
            label: qsTr("Try again")
            onClicked: attachment.retryRequested()
        }
        IconButton {
            objectName: "resumeButton"
            width: 32; height: 32
            visible: attachment.queueState === "paused"
            iconPath: Icons.play
            iconFilled: true
            label: qsTr("Resume")
            onClicked: attachment.resumeRequested()
        }
        IconButton {
            objectName: "cancelButton"
            width: 32; height: 32
            visible: attachment.queued
            iconPath: Icons.close
            // Several are cancelled together here; one alone in the list below.
            label: attachment.failed ? qsTr("Remove from chat")
                : attachment.fileCount > 1 ? qsTr("Cancel all") : qsTr("Cancel")
            onClicked: attachment.cancelRequested()
        }
        IconButton {
            id: removeButton
            objectName: "removeButton"
            width: 32; height: 32
            visible: !attachment.queued
            iconPath: Icons.close
            label: qsTr("Remove from chat")
            onClicked: attachment.removeRequested()
        }
    }
}
