// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Pending offline sends (#1300): a compact panel under the top bar's sync
// icon, listing queued items grouped by device with per-item cancel/retry and
// manual sync, replacing the Home "Waiting to send" banner.
ModalLayer {
    id: panel
    anchors.fill: parent
    z: 120
    visible: pop.shown
    modalActive: opened && visible
    initialFocus: card
    closesWhenCovered: true
    onCoveredByModal: close()

    property Item anchorItem
    property bool opened: false
    property var rows: []
    // The same rows for the list, which keeps the ones that stay.
    SyncModel { id: listed }
    property int waitingCount: 0
    property bool hasFailedOrExpired: false
    signal syncRequested

    function formatQueuedAt(ms) {
        const ts = Number(ms || 0)
        if (ts <= 0)
            return ""
        return new Date(ts).toLocaleTimeString(Qt.locale(), Locale.ShortFormat)
    }

    function itemSubtitle(item) {
        const status = item.status || "waiting"
        const sz = item.totalBytes > 0 ? Format.bytes(item.totalBytes) : ""
        if (status === "sending") {
            if (Number(item.totalBytes || 0) > 0) {
                const pct = Math.round(Math.max(0, Math.min(1, Number(item.progress || 0))) * 100)
                return qsTr("Sending · %1%").arg(pct)
            }
            return qsTr("Sending…")
        }
        if (status === "failed") {
            const reason = item.reason || ""
            return reason.length > 0 ? qsTr("Failed · %1").arg(reason) : qsTr("Failed")
        }
        if (status === "expired") {
            const reason = item.reason || ""
            return reason.length > 0 ? reason : qsTr("Expired")
        }
        if (item.overBluetooth) {
            return sz.length > 0
                ? qsTr("Waits for Wi-Fi or a cable · %1").arg(sz)
                : qsTr("Waits for Wi-Fi or a cable")
        }
        if (item.sleeps && status === "waiting") {
            // The longest of them wait two weeks, what was copied a day.
            const copied = item.itemKind === "clipboard" || item.itemKind === "clipboard_image"
            return ["files", "folder", "link", "handoff_document", "recording"].indexOf(item.itemKind) >= 0
                ? qsTr("Sends when you open NectarLink on it. Kept for two weeks.")
                : copied && Preferences.offlineClipboardRetry === "1d"
                    ? qsTr("Sends when you open NectarLink on it. Kept for a day.")
                    : qsTr("Sends when you open NectarLink on it.")
        }
        const at = formatQueuedAt(item.createdAt)
        const parts = []
        if (at.length > 0)
            parts.push(qsTr("Queued %1").arg(at))
        else
            parts.push(qsTr("Waiting to send"))
        if (sz.length > 0)
            parts.push(sz)
        return parts.join(" · ")
    }

    function rebuildRows() {
        let items = []
        try {
            items = TransferList.sendQueue && TransferList.sendQueue.length > 0
                ? JSON.parse(TransferList.sendQueue) : []
        } catch (e) {
            items = []
        }
        const visibleItems = items.filter(item => !(item.status === "sending" && item.live))
        const groups = []
        const byDevice = {}
        let active = 0
        let failedOrExpired = false
        for (let i = 0; i < visibleItems.length; i++) {
            const item = visibleItems[i]
            const status = String(item.status || "waiting")
            if (status === "waiting" || status === "sending")
                active++
            else if (status === "failed" || status === "expired")
                failedOrExpired = true
            const devId = String(item.deviceId || "")
            const devName = String(item.deviceName || "") || qsTr("Device")
            const key = devId.length > 0 ? devId : devName
            if (!byDevice[key]) {
                byDevice[key] = { deviceId: devId, deviceName: devName, waiting: 0, items: [] }
                groups.push(byDevice[key])
            }
            if (status === "waiting" || status === "sending")
                byDevice[key].waiting++
            byDevice[key].items.push({
                kind: "item",
                id: String(item.id || ""),
                deviceId: devId,
                deviceName: devName,
                itemKind: String(item.kind || ""),
                icon: String(item.icon || ""),
                title: String(item.title || ""),
                status: status,
                reason: String(item.reason || ""),
                totalBytes: Number(item.totalBytes || 0),
                progress: Number(item.progress || 0),
                createdAt: Number(item.createdAt || 0),
                overBluetooth: item.overBluetooth === true,
                sleeps: item.sleeps === true
            })
        }
        const flat = []
        for (let g = 0; g < groups.length; g++) {
            const group = groups[g]
            flat.push({
                kind: "head",
                deviceId: group.deviceId,
                deviceName: group.deviceName,
                count: group.items.length,
                waiting: group.waiting,
                first: g === 0
            })
            for (let j = 0; j < group.items.length; j++)
                flat.push(group.items[j])
        }
        waitingCount = active
        hasFailedOrExpired = failedOrExpired
        rows = flat
        listed.sync(flat.map(row => Object.assign({}, row, {
            id: row.kind === "head" ? "head:" + (row.deviceId || row.deviceName) : "item:" + row.id,
            itemId: row.id || ""
        })))
    }

    function open() {
        rebuildRows()
        list.positionViewAtBeginning()
        opened = true
        card.forceActiveFocus(Qt.PopupFocusReason)
    }

    function close(keyboard) {
        if (!opened)
            return
        if (keyboard !== true)
            previousFocus = null
        opened = false
        if (keyboard === true && anchorItem)
            anchorItem.forceActiveFocus(Qt.TabFocusReason)
        else if (card.activeFocus || card.focus)
            card.focus = false
    }

    Connections {
        target: TransferList
        function onSendQueueChanged() { panel.rebuildRows() }
    }
    Component.onCompleted: rebuildRows()

    Shortcut {
        sequence: "Esc"
        enabled: panel.topmost
        onActivated: panel.close(true)
    }

    MouseArea {
        anchors.fill: parent
        enabled: panel.opened
        acceptedButtons: Qt.AllButtons
        hoverEnabled: true
        onPressed: panel.close()
        onWheel: (wheel) => wheel.accepted = true
    }

    PopOut {
        id: pop
        open: panel.opened
        origin: Qt.point(card.anchorPos.x - x, 0)
        width: Math.min(380, panel.width - 16)
        height: Math.min(header.height + card.bodyHeight + (card.showFooter ? footer.height : 0) + 4, 480, panel.height - y - 12)
        x: Math.max(8, Math.min(card.rtl ? card.anchorPos.x : card.anchorPos.x - width, panel.width - width - 8))
        y: Math.max(card.anchorPos.y + 6, Theme.topBarHeight)
    }
    Item {
        id: card
        objectName: "pendingQueueCard"
        parent: pop.place
        anchors.fill: parent
        readonly property bool rtl: LayoutMirroring.enabled
        readonly property point anchorPos: panel.anchorItem
            ? panel.anchorItem.mapToItem(panel, rtl ? 0 : panel.anchorItem.width, panel.anchorItem.height)
            : Qt.point(rtl ? 8 : panel.width - 8, Theme.topBarHeight)
        readonly property int bodyHeight: panel.rows.length === 0 ? 52 : Math.max(52, list.contentHeight + 8)
        readonly property bool showFooter: panel.waitingCount > 0 || panel.hasFailedOrExpired
        activeFocusOnTab: true
        // Its lower edge follows the rows as they come and go.
        onHeightChanged: edge.follow()
        onVisibleChanged: edge.shown()
        HeightEdge {
            id: edge
            item: card
        }
        Rectangle {
            width: parent.width
            height: edge.value
            radius: Theme.radiusLg
            color: Theme.surfaceContainerHigh
            border.width: 1
            border.color: Theme.outlineVariant
        }

        Accessible.role: Accessible.Dialog
        Accessible.name: qsTr("Waiting to send")

        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            onWheel: (wheel) => wheel.accepted = true
        }

        Item {
            id: header
            width: parent.width
            height: 48

            Row {
                anchors.left: parent.left
                anchors.leftMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                spacing: 8

                Txt {
                    id: titleText
                    text: qsTr("Waiting to send")
                    role: "title"
                    size: 15
                }
                Txt {
                    anchors.baseline: titleText.baseline
                    visible: panel.waitingCount > 0
                    text: String(panel.waitingCount)
                    role: "caption"
                    muted: true
                }
            }

            Row {
                anchors.right: parent.right
                anchors.rightMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                spacing: 2

                IconButton {
                    objectName: "pendingSyncNowBtn"
                    width: 28
                    height: 28
                    iconPath: Icons.refresh
                    iconSize: Theme.iconXs
                    label: qsTr("Sync now")
                    onClicked: {
                        AppController.syncNow()
                        panel.syncRequested()
                    }
                }
                IconButton {
                    id: closeButton
                    objectName: "pendingCloseBtn"
                    width: 28
                    height: 28
                    iconPath: Icons.close
                    iconSize: Theme.iconXs
                    label: qsTr("Close")
                    onClicked: panel.close(Theme.focusVisible(closeButton))
                }
            }
        }

        ListView {
            id: list
            objectName: "pendingQueueList"
            anchors.top: header.bottom
            anchors.bottom: card.showFooter ? footer.top : parent.bottom
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.leftMargin: 12
            anchors.rightMargin: 12
            clip: true
            model: listed
            remove: RowLeaves {}
            boundsBehavior: Flickable.StopAtBounds
            interactive: contentHeight > height
            cacheBuffer: 2000

            delegate: Item {
                id: row
                required property string json
                readonly property var modelData: JSON.parse(json)
                Glide { id: glide }
                ListView.onAdd: if (panel.opened) glide.come(0, Theme.rowTravel)
                readonly property bool isHead: modelData.kind === "head"
                readonly property bool isFailedOrExpired: !isHead && (modelData.status === "failed" || modelData.status === "expired")
                width: ListView.view.width
                height: isHead ? (modelData.first ? 30 : 38) : 52

                // Device group header
                Item {
                    visible: row.isHead
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                    height: 26

                    Txt {
                        anchors.left: parent.left
                        anchors.leftMargin: 4
                        anchors.verticalCenter: parent.verticalCenter
                        text: row.isHead ? row.modelData.deviceName : ""
                        role: "label"
                        verbatim: true
                        color: Theme.primary
                    }

                    Button {
                        objectName: row.isHead ? ("pendingCancelDevice_" + row.modelData.deviceId) : ""
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        visible: row.isHead && row.modelData.waiting > 1 && row.modelData.deviceId.length > 0
                        variant: "text"
                        size: "sm"
                        text: qsTr("Cancel all")
                        onClicked: TransferList.cancelAllQueued(row.modelData.deviceId)
                    }
                }

                // Queued item row
                Row {
                    visible: !row.isHead
                    anchors.left: parent.left
                    anchors.leftMargin: 4
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 10

                    Rectangle {
                        width: 30
                        height: 30
                        anchors.verticalCenter: parent.verticalCenter
                        radius: Theme.graphite ? Theme.radiusSm : 15
                        color: Theme.graphite ? "transparent" : Theme.secondaryContainer
                        border.width: Theme.graphite ? 1 : 0
                        border.color: Theme.outlineVariant

                        Icon {
                            anchors.centerIn: parent
                            size: 16
                            name: row.isHead ? "" : (row.modelData.icon === "folder" ? Icons.folder
                                : row.modelData.icon === "clipboard" ? Icons.clipboard
                                : row.modelData.icon === "link" ? Icons.globe
                                : row.modelData.icon === "task" ? Icons.bolt
                                : row.modelData.icon === "camera" ? Icons.camera
                                : Icons.send)
                            color: Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainerContent
                        }
                    }

                    Column {
                        width: Math.max(60, parent.width - 30 - itemActions.width - 20)
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 2

                        Txt {
                            width: parent.width
                            role: "bodySmall"
                            weight: 600
                            textFormat: Text.PlainText
                            elide: (row.modelData.itemKind === "link" || row.modelData.icon === "link")
                                ? Text.ElideMiddle : Text.ElideRight
                            text: row.isHead ? "" : row.modelData.title
                        }
                        Txt {
                            width: parent.width
                            role: "caption"
                            muted: !row.isFailedOrExpired
                            color: row.isFailedOrExpired ? Theme.error : Theme.surfaceContentVariant
                            elide: Text.ElideRight
                            text: row.isHead ? "" : panel.itemSubtitle(row.modelData)
                        }
                    }

                    Row {
                        id: itemActions
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 2

                        IconButton {
                            objectName: !row.isHead ? ("pendingRetry_" + row.modelData.itemId) : ""
                            visible: row.isFailedOrExpired
                            compact: true
                            iconPath: Icons.refresh
                            iconSize: 16
                            label: qsTr("Retry")
                            onClicked: TransferList.retryQueueItem(row.modelData.itemId)
                        }
                        IconButton {
                            objectName: !row.isHead ? ("pendingCancel_" + row.modelData.itemId) : ""
                            compact: true
                            iconPath: Icons.close
                            iconSize: 16
                            label: row.isFailedOrExpired ? qsTr("Dismiss") : qsTr("Cancel")
                            onClicked: TransferList.cancelQueueItem(row.modelData.itemId)
                        }
                    }
                }
            }

            Txt {
                objectName: "pendingEmptyText"
                visible: panel.rows.length === 0
                y: 12
                x: 4
                width: parent.width - 8
                text: qsTr("Nothing waiting to send.")
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
            }
        }
        ScrollRail { flick: list; inset: 2 }

        Item {
            id: footer
            objectName: "pendingQueueFooter"
            anchors.bottom: parent.bottom
            width: parent.width
            height: card.showFooter ? 42 : 0
            visible: card.showFooter
            Glide {}
            Divider { width: parent.width; anchors.top: parent.top }

            Row {
                anchors.right: parent.right
                anchors.rightMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                spacing: 4

                Button {
                    objectName: "pendingClearBtn"
                    visible: panel.hasFailedOrExpired
                    variant: "text"
                    size: "sm"
                    text: qsTr("Clear")
                    onClicked: TransferList.clearFinishedQueue()
                }
                Button {
                    objectName: "pendingCancelAllBtn"
                    visible: panel.waitingCount > 0
                    variant: "text"
                    size: "sm"
                    text: qsTr("Cancel all")
                    onClicked: TransferList.cancelAllQueued("")
                }
            }
        }
    }
}
