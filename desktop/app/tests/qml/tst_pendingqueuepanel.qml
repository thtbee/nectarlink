// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Pending offline sends panel & sync icon badge (#1300): count badge on the
// sync button, panel grouping items per device with cancel/retry/sync actions.
Item {
    id: root
    width: 640
    height: 520

    function findAll(item, predicate, out) {
        const list = out || []
        if (!item)
            return list
        if (predicate(item))
            list.push(item)
        const kids = item.children || []
        for (let i = 0; i < kids.length; i++)
            findAll(kids[i], predicate, list)
        return list
    }

    function named(item, name) {
        return findAll(item, it => it.objectName === name)[0] || null
    }

    function shownTexts(item) {
        return findAll(item, it => it.visible && typeof it.text === "string" && it.text.length > 0)
            .map(it => it.text)
    }

    IconButton {
        id: syncBtn
        x: root.width - 48
        y: 8
        iconPath: Icons.refresh
        label: "Refresh"
        badgeCount: TransferList.waitingCount
    }

    PendingQueuePanel {
        id: panel
        anchorItem: syncBtn
    }

    TestCase {
        name: "PendingQueuePanel"
        when: windowShown

        function init() {
            TransferList.sendQueue = "[]"
            TransferList.waitingCount = 0
            TransferList.hasFailedOrExpiredQueue = false
            TransferList.queueCalls = []
            AppController.syncNowCalls = 0
            panel.close()
        }

        function test_sync_icon_badge_shows_count_and_caps_at_99_plus() {
            const badge = root.named(syncBtn, "iconButtonBadge")
            verify(badge && !badge.visible, "hidden when nothing is pending")

            TransferList.waitingCount = 3
            verify(badge.visible)
            compare(root.shownTexts(badge), ["3"])

            TransferList.waitingCount = 120
            verify(badge.visible)
            compare(root.shownTexts(badge), ["99+"])

            TransferList.waitingCount = 0
            verify(!badge.visible)
        }

        function test_panel_groups_items_per_device_and_handles_actions() {
            const items = [
                {
                    id: "c1", deviceId: "d1", deviceName: "Pixel 9", kind: "clipboard",
                    icon: "clipboard", title: "Hello clip", status: "waiting", reason: "",
                    totalBytes: 0, progress: 0, createdAt: 1765000000000, live: false, overBluetooth: false
                },
                {
                    id: "c2", deviceId: "d1", deviceName: "Pixel 9", kind: "clipboard_image",
                    icon: "clipboard", title: "Copied image", status: "waiting", reason: "",
                    totalBytes: 805888, progress: 0, createdAt: 1765000060000, live: false, overBluetooth: true
                },
                {
                    id: "f1", deviceId: "d2", deviceName: "Laptop", kind: "files",
                    icon: "file", title: "notes.txt", status: "failed", reason: "Device unreachable",
                    totalBytes: 4096, progress: 0, createdAt: 1765000120000, live: false, overBluetooth: false
                }
            ]
            TransferList.sendQueue = JSON.stringify(items)
            TransferList.waitingCount = 2
            TransferList.hasFailedOrExpiredQueue = true

            panel.open()
            verify(panel.opened)
            waitForRendering(panel, 500)
            compare(panel.waitingCount, 2)
            // 2 device headers + 3 items = 5 rows, grouped by device.
            compare(panel.rows.map(r => r.kind === "head" ? "#" + r.deviceName : r.id),
                ["#Pixel 9", "c1", "c2", "#Laptop", "f1"])
            verify(panel.itemSubtitle(panel.rows[2]).indexOf("Waits for Wi-Fi or a cable") === 0)
            verify(panel.itemSubtitle(panel.rows[4]).indexOf("Failed") === 0)

            // Cancel single item.
            const cancelOne = root.named(panel, "pendingCancel_c1")
            verify(cancelOne && cancelOne.visible)
            cancelOne.clicked()
            compare(TransferList.queueCalls[0], { name: "cancelQueueItem", args: ["c1"] })

            // Cancel all for Pixel 9 (2 waiting items on d1).
            const cancelDev = root.named(panel, "pendingCancelDevice_d1")
            verify(cancelDev && cancelDev.visible)
            cancelDev.clicked()
            compare(TransferList.queueCalls[1], { name: "cancelAllQueued", args: ["d1"] })

            // Retry failed item on Laptop.
            const retryBtn = root.named(panel, "pendingRetry_f1")
            verify(retryBtn && retryBtn.visible)
            retryBtn.clicked()
            compare(TransferList.queueCalls[2], { name: "retryQueueItem", args: ["f1"] })

            // Sync now button in panel header.
            const syncNowBtn = root.named(panel, "pendingSyncNowBtn")
            verify(syncNowBtn && syncNowBtn.visible)
            syncNowBtn.clicked()
            compare(AppController.syncNowCalls, 1)

            // Footer Clear and Cancel all buttons.
            const clearBtn = root.named(panel, "pendingClearBtn")
            const cancelAllBtn = root.named(panel, "pendingCancelAllBtn")
            verify(clearBtn && clearBtn.visible)
            verify(cancelAllBtn && cancelAllBtn.visible)
            clearBtn.clicked()
            cancelAllBtn.clicked()
            compare(TransferList.queueCalls[3], { name: "clearFinishedQueue", args: [] })
            compare(TransferList.queueCalls[4], { name: "cancelAllQueued", args: [""] })
        }

        function test_empty_queue_shows_empty_note() {
            panel.open()
            verify(panel.opened)
            waitForRendering(panel, 500)
            compare(panel.rows.length, 0)
            const empty = root.named(panel, "pendingEmptyText")
            verify(empty && empty.visible)
        }

        function test_live_sending_item_hidden_without_cancel_all_footer() {
            const liveOnly = [
                {
                    id: "f-live", deviceId: "d1", deviceName: "Pixel 9", kind: "files",
                    icon: "file", title: "video.mp4", status: "sending", reason: "",
                    totalBytes: 1048576, progress: 0.4, createdAt: 1765000000000,
                    live: true, overBluetooth: false
                }
            ]
            TransferList.sendQueue = JSON.stringify(liveOnly)
            // Even if the global waitingCount property is out of sync, the panel
            // must not offer "Cancel all" over an empty list.
            TransferList.waitingCount = 1
            TransferList.hasFailedOrExpiredQueue = false

            panel.open()
            verify(panel.opened)
            waitForRendering(panel, 500)
            compare(panel.rows.length, 0)
            compare(panel.waitingCount, 0)
            compare(panel.hasFailedOrExpired, false)
            const empty = root.named(panel, "pendingEmptyText")
            const footer = root.named(panel, "pendingQueueFooter")
            const clearBtn = root.named(panel, "pendingClearBtn")
            const cancelAllBtn = root.named(panel, "pendingCancelAllBtn")
            verify(empty && empty.visible)
            verify(footer && !footer.visible)
            compare(footer.height, 0)
            verify(clearBtn && !clearBtn.visible)
            verify(cancelAllBtn && !cancelAllBtn.visible)

            // With a failed item alongside the live transfer, show footer + Clear only.
            const liveAndFailed = liveOnly.concat([
                {
                    id: "f-fail", deviceId: "d1", deviceName: "Pixel 9", kind: "files",
                    icon: "file", title: "old.txt", status: "failed", reason: "Offline",
                    totalBytes: 256, progress: 0, createdAt: 1765000060000,
                    live: false, overBluetooth: false
                }
            ])
            // The global flag stays stale (false): the panel must go by its own rows.
            TransferList.sendQueue = JSON.stringify(liveAndFailed)
            waitForRendering(panel, 500)
            compare(panel.waitingCount, 0)
            compare(panel.hasFailedOrExpired, true)
            verify(footer.visible)
            verify(footer.height > 0)
            verify(clearBtn.visible)
            verify(!cancelAllBtn.visible)

            // An expired item counts the same as a failed one.
            const liveAndExpired = liveOnly.concat([
                {
                    id: "f-expired", deviceId: "d1", deviceName: "Pixel 9", kind: "files",
                    icon: "file", title: "old.txt", status: "expired", reason: "Expired",
                    totalBytes: 256, progress: 0, createdAt: 1765000060000,
                    live: false, overBluetooth: false
                }
            ])
            TransferList.sendQueue = JSON.stringify(liveAndExpired)
            waitForRendering(panel, 500)
            compare(panel.waitingCount, 0)
            compare(panel.hasFailedOrExpired, true)
            verify(footer.visible)
            verify(clearBtn.visible)
            verify(!cancelAllBtn.visible)
        }
    }
}
