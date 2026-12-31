// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Layouts
import app.nectarlink

// The Photos card that follows a copy from the phone.
Rectangle {
    id: transferCard
    required property Item page

    objectName: "photoTransferCard"
    z: 20
    anchors.right: parent.right
    anchors.bottom: parent.bottom
    anchors.margins: 12
    width: Math.max(0, Math.min(352, parent.width - 24))
    height: Math.max(0, Math.min(transferColumn.implicitHeight + 26,
                                Math.max(170, page.height * 0.45), page.height - 24))
    readonly property var job: page.photoDownload
    readonly property bool jobDone: job !== null && job.done === true
    readonly property bool waiting: job !== null && !jobDone && job.waiting === true
    readonly property bool hasTransfers: {
        for (let i = 0; i < transferItems.count; i++) {
            const row = transferItems.itemAt(i)
            if (row && row.relevant)
                return true
        }
        return false
    }
    visible: page.photosActive && (Photos.saving || hasTransfers || jobDone)
    radius: Theme.radiusMd
    color: Theme.menuSurface
    border.width: 1
    border.color: Theme.outlineVariant
    Accessible.role: Accessible.Pane
    Accessible.name: qsTranslate("PhotosPage", "Transfers")

    // It hangs from its lower corner and grows upwards: it only fades in.
    Glide { moves: false; comes: true }

    Flickable {
        id: transferViewport
        anchors.fill: parent
        anchors.margins: 13
        clip: true
        contentWidth: width
        contentHeight: transferColumn.implicitHeight
        boundsBehavior: Flickable.StopAtBounds

        Column {
            id: transferColumn
            width: transferViewport.width
            spacing: 9
            RowLayout {
                width: parent.width
                spacing: 10
                Rectangle {
                    Layout.preferredWidth: 32
                    Layout.preferredHeight: 32
                    Layout.alignment: Qt.AlignTop
                    radius: Theme.graphite ? Theme.radiusSm : Theme.pill(height)
                    color: Theme.graphite ? "transparent" : Theme.secondaryContainer
                    border.width: Theme.graphite ? 1 : 0
                    border.color: Theme.outlineVariant
                    Icon {
                        anchors.centerIn: parent
                        size: Theme.iconSm
                        name: transferCard.jobDone ? Icons.check
                            : !transferCard.job ? Icons.folder
                            : transferCard.job.moving ? Icons.send : Icons.download
                        color: Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainerContent
                    }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 3
                    Txt {
                        objectName: "photoTransferTitle"
                        Layout.fillWidth: true
                        role: "title"
                        size: 14
                        wrapMode: Text.Wrap
                        elide: Text.ElideNone
                        text: {
                            if (!transferCard.job)
                                return page.deviceName.length > 0
                                    ? qsTranslate("PhotosPage", "Transfers · %1").arg(page.deviceName) : qsTranslate("PhotosPage", "Transfers")
                            if (transferCard.jobDone) {
                                const completed = Number(transferCard.job.completed || 0)
                                const total = Number(transferCard.job.total || 0)
                                if (transferCard.job.stopped) {
                                    if (completed > 0) {
                                        if (transferCard.job.moving) {
                                            return qsTranslate("PhotosPage", "Moved %1 of %n photos", "", total).arg(completed)
                                        }
                                        return qsTranslate("PhotosPage", "Copied %1 of %n photos", "", total).arg(completed)
                                    }
                                    return transferCard.job.moving ? qsTranslate("PhotosPage", "Move stopped") : qsTranslate("PhotosPage", "Copy stopped")
                                }
                                if (transferCard.job.moving) {
                                    return completed === 1
                                        ? qsTranslate("PhotosPage", "Moved 1 photo")
                                        : qsTranslate("PhotosPage", "Moved %n photos", "", completed)
                                }
                                return completed === 1
                                    ? qsTranslate("PhotosPage", "Copied 1 photo")
                                    : qsTranslate("PhotosPage", "Copied %n photos", "", completed)
                            }
                            return transferCard.job.total === 1
                                ? (transferCard.job.moving ? qsTranslate("PhotosPage", "Moving 1 item") : qsTranslate("PhotosPage", "Saving 1 item"))
                                : transferCard.job.moving ? qsTranslate("PhotosPage", "Moving %n items", "", transferCard.job.total)
                                                          : qsTranslate("PhotosPage", "Saving %n items", "", transferCard.job.total)
                        }
                    }
                    Txt {
                        id: destination
                        Layout.fillWidth: true
                        visible: transferCard.job !== null
                        role: "bodySmall"
                        muted: true
                        elide: Text.ElideMiddle
                        text: transferCard.job ? qsTranslate("PhotosPage", "To %1").arg(transferCard.job.folder) : ""
                        HoverHandler { id: pathHover }
                        Accessible.description: transferCard.job ? transferCard.job.folder : ""
                        // The whole path while the pointer is on a shortened one.
                        Rectangle {
                            visible: destination.truncated && pathHover.hovered
                            z: 10
                            x: 0
                            y: destination.height + 4
                            width: Math.min(fullPath.implicitWidth + 16, transferCard.width - 26)
                            height: fullPath.implicitHeight + 10
                            radius: Theme.radiusSm
                            color: Theme.menuSurface
                            border.width: 1
                            border.color: Theme.outlineVariant
                            Txt {
                                id: fullPath
                                anchors.left: parent.left
                                anchors.leftMargin: 8
                                y: 5
                                width: parent.width - 16
                                role: "bodySmall"
                                elide: Text.ElideMiddle
                                text: destination.text
                            }
                        }
                    }
                }
                IconButton {
                    objectName: "closeTransferCard"
                    Layout.alignment: Qt.AlignTop
                    visible: transferCard.jobDone
                    compact: true
                    iconSize: 16
                    iconPath: Icons.close
                    label: qsTranslate("PhotosPage", "Close")
                    onClicked: Photos.dismissDownload()
                }
            }
            Rectangle {
                width: parent.width
                height: 1
                visible: !transferCard.jobDone
                    || transferCard.job.canShowFiles === true
                    || String(transferCard.job.statusText || "").length > 0
                color: Theme.outlineVariant
            }
            Txt {
                objectName: "photoTransferStatus"
                width: parent.width
                visible: transferCard.jobDone && String(transferCard.job.statusText || "").length > 0
                role: "bodySmall"
                muted: true
                wrapMode: Text.Wrap
                elide: Text.ElideNone
                text: transferCard.job ? String(transferCard.job.statusText || "") : ""
            }
            Row {
                anchors.right: parent.right
                visible: transferCard.jobDone && transferCard.job.canShowFiles === true
                spacing: 8
                Button {
                    objectName: "showDownloadedFilesButton"
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.folder
                    text: qsTranslate("PhotosPage", "Show files")
                    onClicked: Photos.showDownloadedFiles()
                }
            }
            Txt {
                width: parent.width
                visible: transferCard.job !== null && !transferCard.jobDone && transferCard.job.batches > 1
                role: "bodySmall"
                muted: true
                wrapMode: Text.Wrap
                elide: Text.ElideNone
                text: transferCard.job ? qsTranslate("PhotosPage", "Batch %1/%2 · %3 saved · %4 queued")
                    .arg(transferCard.job.batch).arg(transferCard.job.batches)
                    .arg(transferCard.job.completed).arg(transferCard.job.queued) : ""
            }
            // The phone fell asleep in the middle: the save goes on by itself
            // once its app is open.
            RowLayout {
                width: parent.width
                visible: transferCard.waiting
                spacing: 8
                Txt {
                    objectName: "photoTransferWaiting"
                    Layout.fillWidth: true
                    role: "bodySmall"
                    wrapMode: Text.Wrap
                    elide: Text.ElideNone
                    text: Iphone.wakeHint(page.deviceName)
                }
                IconButton {
                    objectName: "cancelWaitingSave"
                    iconSize: 16
                    iconPath: Icons.close
                    label: qsTranslate("PhotosPage", "Cancel transfer")
                    onClicked: Photos.cancelWaitingSave()
                }
            }
            Txt {
                width: parent.width
                visible: Photos.saving && !transferCard.hasTransfers && !transferCard.jobDone && !transferCard.waiting
                role: "bodySmall"
                muted: true
                wrapMode: Text.Wrap
                elide: Text.ElideNone
                text: qsTranslate("PhotosPage", "Preparing or finishing photos…")
            }
            Repeater {
                id: transferItems
                model: page.photosActive ? TransferList : null
                delegate: Column {
                    id: transfer
                    required property string transferId
                    required property string deviceId
                    required property real progress
                    required property real done
                    required property real total
                    required property real rate
                    required property string status
                    readonly property bool relevant: deviceId === page.deviceId
                        && ["requested", "running", "waiting", "preparing", "paused"].includes(status)
                        && (!transferCard.job || transferId === transferCard.job.id)
                    width: transferColumn.width
                    spacing: 5
                    visible: relevant

                    RowLayout {
                        width: parent.width
                        spacing: 8
                        Txt {
                            Layout.fillWidth: true
                            role: "bodySmall"
                            wrapMode: Text.Wrap
                            elide: Text.ElideNone
                            text: transfer.status === "paused" ? qsTranslate("PhotosPage", "Paused")
                                : transfer.status === "preparing" ? qsTranslate("TransferItem", "Preparing · %1 of %2")
                                    .arg(Format.bytes(transfer.done)).arg(Format.bytes(transfer.total))
                                : transfer.status === "waiting" ? (Iphone.asleep(page.deviceId) ? Iphone.wakeHint(page.deviceName)
                                    : qsTranslate("PhotosPage", "Waiting for %1").arg(page.deviceName))
                                : qsTranslate("PhotosPage", "%1% · %2 / %3").arg(Math.floor(transfer.progress * 100))
                                    .arg(Format.bytes(transfer.done)).arg(Format.bytes(transfer.total))
                                    + (transfer.rate > 0 ? " · " + qsTranslate("PhotosPage", "%1/s").arg(Format.bytes(transfer.rate)) : "")
                        }
                        Row {
                            spacing: 4
                            IconButton {
                                tonal: true
                                iconSize: 16
                                visible: transfer.status === "running" || transfer.status === "paused"
                                iconPath: transfer.status === "paused" ? Icons.play : Icons.pause
                                label: transfer.status === "paused" ? qsTranslate("PhotosPage", "Resume") : qsTranslate("PhotosPage", "Pause")
                                onClicked: transfer.status === "paused" ? TransferList.resume(transfer.transferId)
                                    : TransferList.pause(transfer.transferId)
                            }
                            IconButton {
                                iconSize: 16
                                iconPath: Icons.close
                                label: qsTranslate("PhotosPage", "Cancel transfer")
                                onClicked: TransferList.cancel(transfer.transferId)
                            }
                        }
                    }
                    ProgressBar {
                        width: parent.width
                        color: Theme.outlineVariant
                        value: transfer.progress
                        fill: transfer.status === "paused" ? Theme.surfaceContentVariant : Theme.primary
                        label: qsTranslate("PhotosPage", "Transfer progress")
                    }
                }
            }
        }
    }
    ScrollRail { flick: transferViewport; inset: 2 }
}
