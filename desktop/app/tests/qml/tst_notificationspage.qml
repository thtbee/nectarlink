// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

Item {
    id: root
    width: 960
    height: 700

    property var sourceRows: []
    ListModel { id: testNotifications }
    // Stand in for the Rust model's search, device scope and summary properties.
    function updateModel() {
        testNotifications.clear()
        let dismissible = false
        for (const row of sourceRows) {
            if (NotificationList.deviceFilter && row.deviceId !== NotificationList.deviceFilter)
                continue
            const hay = [row.appName, row.title, row.text, row.sub, row.deviceName].join(" ").toLowerCase()
            if (!hay.includes(NotificationList.search))
                continue
            testNotifications.append(row)
            dismissible = dismissible || !row.ongoing || (row.groupCount > 1 && !row.groupExpanded)
        }
        NotificationList.visibleCount = testNotifications.count
        NotificationList.hasDismissible = dismissible
    }
    Connections {
        target: NotificationList
        function onDeviceFilterChanged() { root.updateModel() }
        function onSearchChanged() { root.updateModel() }
    }

    NotificationsPage {
        id: page
        anchors.fill: parent
        active: true
        notificationModel: testNotifications
    }

    Component { id: spy; SignalSpy { signalName: "imageClicked" } }

    TestCase {
        name: "NotificationsPage"
        when: windowShown

        function makeRow(opts) {
            return {
                deviceId: opts.deviceId || "dev-1",
                deviceName: opts.deviceName || "Pixel 9",
                key: opts.key || "k1",
                app: opts.app || "com.chat",
                appName: opts.appName || "Chat",
                title: opts.title !== undefined ? opts.title : "Sam",
                text: opts.text !== undefined ? opts.text : "On my way",
                sub: opts.sub || "",
                when: opts.when || Date.now(),
                iconUrl: "",
                imageId: opts.imageId || "",
                actions: opts.actions || "[]",
                replyAction: opts.replyAction || "",
                replyLabel: opts.replyLabel || "",
                replies: opts.replies || "[]",
                otpCode: opts.otpCode || "",
                live: "",
                ongoing: Boolean(opts.ongoing),
                groupCount: opts.groupCount || 1,
                groupIndex: opts.groupIndex || 0,
                groupExpanded: Boolean(opts.groupExpanded),
                groupSummary: opts.groupSummary || ""
            }
        }

        function setDevices(list) {
            DeviceList.clear()
            for (let i = 0; i < list.length; i++)
                DeviceList.append(list[i])
            DeviceList.revision += 1
        }

        function setRows(rows) {
            root.sourceRows = []
            let total = 0
            for (let i = 0; i < rows.length; i++) {
                const r = makeRow(rows[i])
                root.sourceRows.push(r)
                if (r.groupIndex === 0)
                    total += r.groupCount
            }
            NotificationList.count = total
            root.updateModel()
            wait(0)
        }

        function init() {
            NotificationList.reset()
            Preferences.openNotificationsInApp = false
            Mirror.reset()
            DeviceList.clear()
            DeviceList.revision += 1
            root.sourceRows = []
            AppController.currentPage = "notifications"
            AppController.openedGuideDoc = ""
            AppController.featureStates = ({})
            AppController.capsRevision += 1
            AppController.notificationsPaused = false
            Appearance.toastsEnabled = true
            page.deviceId = ""
            page.deviceName = ""
            page.deviceFilter = ""
            page.confirmClearAll = false
            page.active = true
            AppController.clearNotificationsAsked = false
            const search = findChild(page, "searchInput")
            if (search)
                search.text = ""
            root.updateModel()
            wait(10)
        }

        // Pictures are sealed on the disk: the item asks for the one it shows.
        function test_a_picture_is_asked_for_and_opened_by_its_id() {
            NotificationList.pictures = { "00000000000000a1.pic": "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEUlEQVR4nGP4v4DhPwgzwBgAX4oKeUfxrOMAAAAASUVORK5CYII=" }
            setRows([{ key: "k1", imageId: "00000000000000a1.pic" }, { key: "k2", app: "com.mail" }])
            const repeater = findChild(page, "notificationsRepeater")
            const picture = findChild(repeater.itemAt(0), "notificationPicture")
            tryCompare(picture, "visible", true)
            compare(findChild(repeater.itemAt(1), "notificationPicture").visible, false)
            const clicked = createTemporaryObject(spy, root, { target: repeater.itemAt(0) })
            repeater.itemAt(0).imageClicked(repeater.itemAt(0).imageId)
            compare(clicked.signalArguments[0][0], "00000000000000a1.pic")
            // Closed again: the page is the same one for every test here.
            const sheet = findChild(page, "notificationImageSheet")
            verify(sheet.opened)
            compare(sheet.imageId, "00000000000000a1.pic")
            sheet.close()
            tryCompare(sheet, "visible", false)
        }

        // One that didn't reach the phone says so, with all of its words.
        function test_a_reply_that_wasnt_sent_stays_with_its_words() {
            const long = "On my way. ".repeat(60).trim()
            const show = (r) => {
                setRows([{ key: "k1", replies: JSON.stringify([r]) }])
                return findChild(findChild(page, "notificationsRepeater").itemAt(0), "sentReply")
            }
            const failed = show({ text: long, pending: false, problem: "failed" })
            compare(failed.text, "Not sent · " + long)
            verify(!failed.truncated)
            verify(show({ text: "Yes", pending: false, problem: "unsure" }).text.startsWith("May not have gone out."))
            compare(show({ text: "Yes", pending: false, problem: "" }).text, "You: Yes")
            compare(show({ text: "Yes", pending: true, problem: "" }).text, "Sending: Yes")
            // The next test clicks: nothing may still be moving.
            setRows([])
            wait(500)
        }

        // What's below a picture doesn't move when it has loaded.
        function test_a_picture_has_its_room_before_it_has_loaded() {
            const square = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEUlEQVR4nGP4v4DhPwgzwBgAX4oKeUfxrOMAAAAASUVORK5CYII="
            NotificationList.pictures = { "00000000000000a2.pic": square }
            NotificationList.shapes = { "00000000000000a2.pic": 1 }
            setRows([{ key: "k1", imageId: "00000000000000a2.pic" }])
            const picture = findChild(findChild(page, "notificationsRepeater").itemAt(0), "notificationPicture")
            const room = Math.min(220, picture.width)
            verify(picture.visible)
            compare(picture.height, room)
            tryCompare(picture, "status", Image.Ready)
            compare(picture.height, room)
        }

        function test_list_shows_items_and_phone_name_when_multiple_paired() {
            setDevices([
                { deviceId: "dev-1", name: "Pixel 9", kind: "phone" },
                { deviceId: "dev-2", name: "Galaxy Tab", kind: "tablet" }
            ])
            page.deviceId = "dev-1"
            setRows([
                { deviceId: "dev-1", deviceName: "Pixel 9", key: "k1", appName: "Messages", title: "Alex", text: "Lunch?" },
                { deviceId: "dev-2", deviceName: "Galaxy Tab", key: "k2", appName: "Mail", title: "Updates", text: "Weekly digest" }
            ])

            const emptyState = findChild(page, "emptyState")
            const repeater = findChild(page, "notificationsRepeater")
            compare(emptyState.visible, false)
            compare(page.visibleRowCount, 2)
            compare(repeater.count, 2)

            const firstItem = repeater.itemAt(0)
            const firstMeta = findChild(firstItem, "metaLabel")
            verify(firstMeta.text.indexOf("Pixel 9") >= 0, "phone name shows when multiple phones are paired")

            const phoneFilterRow = findChild(page, "phoneFilterRow")
            compare(phoneFilterRow.visible, true)

            // Filtering to the second device narrows the list.
            page.deviceFilter = "dev-2"
            compare(page.visibleRowCount, 1)
            compare(repeater.count, 1)
            compare(repeater.itemAt(0).deviceId, "dev-2")

            // With only one paired phone, phone name and filter bar stay hidden.
            page.deviceFilter = ""
            setDevices([{ deviceId: "dev-1", name: "Pixel 9", kind: "phone" }])
            compare(phoneFilterRow.visible, false)
            compare(findChild(repeater.itemAt(0), "metaLabel").text.indexOf("Pixel 9"), -1)

            // When the shell shows its top DevicePillBar, the page hides its own
            // filter row while keeping deviceFilter active.
            setDevices([
                { deviceId: "dev-1", name: "Pixel 9", kind: "phone" },
                { deviceId: "dev-2", name: "Galaxy Tab", kind: "tablet" }
            ])
            page.externalDeviceBar = true
            compare(phoneFilterRow.visible, false)
            page.deviceFilter = "dev-2"
            compare(page.visibleRowCount, 1)
            page.externalDeviceBar = false
        }

        function test_dismiss_button_copy_and_delete_key_emit_actions() {
            setDevices([{ deviceId: "dev-1", name: "Pixel 9", kind: "phone" }])
            setRows([
                { deviceId: "dev-1", deviceName: "Pixel 9", key: "n1", appName: "Chat", title: "Sam", text: "Hello there" },
                { deviceId: "dev-1", deviceName: "Pixel 9", key: "n2", appName: "Mail", title: "Billing", text: "Receipt" }
            ])

            const repeater = findChild(page, "notificationsRepeater")
            const firstItem = repeater.itemAt(0)
            const dismissBtn = findChild(firstItem, "dismissButton")
            const copyBtn = findChild(firstItem, "copyButton")

            verify(copyBtn.visible)
            mouseClick(copyBtn)
            compare(NotificationList.copyTextCalls.length, 1)
            compare(NotificationList.copyTextCalls[0].title, "Sam")
            compare(NotificationList.copyTextCalls[0].text, "Hello there")

            mouseClick(dismissBtn)
            compare(NotificationList.dismissCalls.length, 1)
            compare(NotificationList.dismissCalls[0].device, "dev-1")
            compare(NotificationList.dismissCalls[0].key, "n1")

            // Pressing Delete on a focused notification dismisses it too.
            const secondItem = repeater.itemAt(1)
            secondItem.forceActiveFocus(Qt.TabFocusReason)
            verify(secondItem.activeFocus)
            keyClick(Qt.Key_Delete)
            compare(NotificationList.dismissCalls.length, 2)
            compare(NotificationList.dismissCalls[1].device, "dev-1")
            compare(NotificationList.dismissCalls[1].key, "n2")
        }

        // A thousand rows once meant a thousand items, and half a second's freeze.
        function test_only_the_rows_near_the_view_are_made() {
            setDevices([{ deviceId: "dev-1", name: "Pixel 9", kind: "phone" }])
            const rows = []
            for (let i = 0; i < 300; i++)
                rows.push({ deviceId: "dev-1", deviceName: "Pixel 9", key: "k" + i, appName: "App", title: "Note " + i, text: "Text", replyAction: "r" })
            setRows(rows)
            const list = findChild(page, "notificationsRepeater")
            compare(list.count, 300)
            verify(list.itemAt(0) !== null)
            compare(list.itemAt(299), null)

            // A reply half written is there again after scrolling away and back.
            list.itemAt(0).replying = true
            list.itemAt(0).replyText = "On my way"
            list.positionViewAtEnd()
            tryVerify(() => list.itemAtIndex(0) === null)
            list.positionViewAtBeginning()
            tryVerify(() => list.itemAt(0) !== null)
            compare(list.itemAt(0).replyText, "On my way")
            verify(list.itemAt(0).replying)
            list.itemAt(0).replying = false
        }

        function test_clear_all_asks_before_dismissing() {
            setDevices([{ deviceId: "dev-1", name: "Pixel 9", kind: "phone" }])
            setRows([
                { deviceId: "dev-1", deviceName: "Pixel 9", key: "k1", title: "One", text: "First" },
                { deviceId: "dev-1", deviceName: "Pixel 9", key: "k2", title: "Two", text: "Second" }
            ])

            const clearAllBtn = findChild(page, "clearAllButton")
            const confirmBar = findChild(page, "confirmClearBar")
            const cancelBtn = findChild(page, "cancelClearButton")
            const confirmBtn = findChild(page, "confirmClearButton")

            compare(clearAllBtn.visible, true)
            compare(confirmBar.visible, false)

            // First click only asks for confirmation.
            waitForRendering(clearAllBtn, 500)
            mouseClick(clearAllBtn)
            tryVerify(() => confirmBar.visible && cancelBtn.width > 0, 1000)
            waitForRendering(cancelBtn, 500)
            compare(NotificationList.dismissAllCalls.length, 0)

            // Cancel closes confirmation without clearing.
            mouseClick(cancelBtn)
            tryVerify(() => !confirmBar.visible, 1000)
            compare(NotificationList.dismissAllCalls.length, 0)

            // Confirming clears all.
            mouseClick(clearAllBtn)
            tryVerify(() => confirmBar.visible && confirmBtn.width > 0, 1000)
            waitForRendering(confirmBtn, 500)
            mouseClick(confirmBtn)
            tryVerify(() => !confirmBar.visible, 1000)
            compare(NotificationList.dismissAllCalls.length, 1)
            compare(NotificationList.dismissAllCalls[0], "")
        }

        // Clear phone notifications in the tray's menu: asked here, about every phone.
        function test_the_tray_menu_asks_about_every_phone() {
            setDevices([
                { deviceId: "dev-1", name: "Pixel 9", kind: "phone" },
                { deviceId: "dev-2", name: "Galaxy", kind: "phone" }
            ])
            setRows([
                { deviceId: "dev-1", deviceName: "Pixel 9", key: "k1", title: "One", text: "First" },
                { deviceId: "dev-2", deviceName: "Galaxy", key: "k2", title: "Two", text: "Second" }
            ])
            const confirmBar = findChild(page, "confirmClearBar")
            page.deviceFilter = "dev-1"
            findChild(page, "searchInput").text = "One"

            // Another page is on show: it waits for this one.
            page.active = false
            AppController.clearNotificationsAsked = true
            wait(50)
            compare(AppController.clearNotificationsAsked, true)
            page.active = true
            tryVerify(() => confirmBar.visible, 1000)
            compare(AppController.clearNotificationsAsked, false)
            compare(page.deviceFilter, "")
            compare(NotificationList.dismissAllCalls.length, 0, "nothing goes before a yes")
            tryVerify(() => findChild(page, "cancelClearButton").activeFocus, 1000)

            const confirmBtn = findChild(page, "confirmClearButton")
            waitForRendering(confirmBtn, 500)
            mouseClick(confirmBtn)
            compare(NotificationList.dismissAllCalls, [""])
            verify(!page.confirmClearAll)

            // It was only about then: the page doesn't ask again by itself.
            page.active = false
            page.active = true
            wait(50)
            verify(!page.confirmClearAll)

            // Gone meanwhile: nothing to ask about.
            setRows([])
            AppController.clearNotificationsAsked = true
            tryCompare(AppController, "clearNotificationsAsked", false)
            verify(!page.confirmClearAll)
        }

        function test_a_desktop_widget_opens_the_reply_it_asked_for() {
            setRows([
                { deviceId: "dev-1", key: "0|chat|1", title: "One", text: "First", replyAction: "r" },
                { deviceId: "dev-1", key: "0|chat|2", title: "Two", text: "Second", replyAction: "r" }
            ])
            NotificationList.rowKeys = []
            findChild(page, "searchInput").text = "One"
            page.active = false
            AppController.replyAsked = "dev-1|0|chat|2"
            wait(50)
            compare(AppController.replyAsked, "dev-1|0|chat|2", "it waits for the page")
            page.active = true
            tryCompare(AppController, "replyAsked", "")
            compare(findChild(page, "searchInput").text, "")
            // The rows are back a moment later.
            const list = findChild(page, "notificationsRepeater")
            wait(120)
            verify(!list.itemAt(1).replying)
            NotificationList.rowKeys = ["dev-1|0|chat|1", "dev-1|0|chat|2"]
            tryVerify(() => list.itemAt(1).replying, 1000)
            verify(!list.itemAt(0).replying)
            compare(NotificationList.replyCalls.length, 0, "nothing goes by itself")

            // Asked again, what's written stays.
            list.itemAt(1).replyText = "On my way"
            AppController.replyAsked = "dev-1|0|chat|2"
            tryCompare(AppController, "replyAsked", "")
            wait(120)
            compare(list.itemAt(1).replyText, "On my way")
            list.itemAt(1).endReply()
        }

        function test_empty_state_and_notification_access_guidance() {
            setDevices([{ deviceId: "dev-1", name: "Pixel 9", kind: "phone" }])
            page.deviceId = "dev-1"
            AppController.featureStates = ({
                "dev-1:notifications.mirror": { state: "available" }
            })
            AppController.capsRevision += 1
            setRows([])

            const emptyState = findChild(page, "emptyState")
            const emptyTitle = findChild(page, "emptyTitle")
            const guidanceBtn = findChild(page, "guidanceButton")
            compare(emptyState.visible, true)
            compare(emptyTitle.text, "No notifications yet")
            compare(guidanceBtn.visible, false)

            // When Notification access is locked, show guidance button and open docs on click.
            AppController.featureStates = ({
                "dev-1:notifications.mirror": {
                    state: "locked",
                    action: "grantPermission",
                    target: "notification_access"
                }
            })
            AppController.capsRevision += 1
            tryVerify(() => guidanceBtn.visible && guidanceBtn.width > 0 && guidanceBtn.height > 0, 1000)
            waitForRendering(guidanceBtn, 500)
            compare(emptyTitle.text, "Notification access is off")
            mouseClick(guidanceBtn, guidanceBtn.width / 2, guidanceBtn.height / 2)
            compare(AppController.currentPage, "guide")
            compare(AppController.openedGuideDoc, "notifications")
        }

        function test_search_filters_and_empty_search_recovers() {
            setDevices([{ deviceId: "dev-1", name: "Pixel 9", kind: "phone" }])
            setRows([
                { deviceId: "dev-1", deviceName: "Pixel 9", key: "k1", appName: "Calendar", title: "Standup", text: "10:00 AM" },
                { deviceId: "dev-1", deviceName: "Pixel 9", key: "k2", appName: "Bank", title: "Alert", text: "Card used" }
            ])

            const search = findChild(page, "searchInput")
            const emptyState = findChild(page, "emptyState")
            const emptyTitle = findChild(page, "emptyTitle")
            const clearFiltersBtn = findChild(page, "clearFiltersButton")

            const clearAllBtn = findChild(page, "clearAllButton")
            compare(clearAllBtn.visible, true)

            // The model gets the search too, so it can look inside collapsed groups.
            search.text = "  StandUp "
            compare(NotificationList.search, "standup")
            compare(page.visibleRowCount, 1)
            compare(emptyState.visible, false)
            // Clear all would clear more than the search shows, so it waits.
            compare(clearAllBtn.visible, false)

            search.text = "no-such-match"
            tryVerify(() => clearFiltersBtn.visible && clearFiltersBtn.width > 0 && clearFiltersBtn.height > 0, 1000)
            waitForRendering(clearFiltersBtn, 500)
            compare(page.visibleRowCount, 0)
            compare(emptyState.visible, true)
            compare(emptyTitle.text, "No matching notifications")
            compare(clearFiltersBtn.visible, true)

            mouseClick(clearFiltersBtn, clearFiltersBtn.width / 2, clearFiltersBtn.height / 2)
            tryVerify(() => search.text === "" && page.visibleRowCount === 2, 1000)
            compare(emptyState.visible, false)
            compare(NotificationList.search, "")

            // Keep matching rows alive even if they belong to a collapsed group.
            search.text = "bank"
            compare(NotificationList.search, "bank")
            page.active = false
            compare(NotificationList.search, "bank")
            page.active = true
            compare(NotificationList.search, "bank")
        }

        function test_arrow_keys_inline_reply_group_actions_and_open_app() {
            setDevices([{ deviceId: "dev-1", name: "Pixel 9", kind: "phone" }])
            page.deviceId = "dev-1"
            AppController.featureStates = ({
                "dev-1:mirroring.app_windows": { state: "available" }
            })
            AppController.capsRevision += 1
            setRows([
                {
                    deviceId: "dev-1",
                    deviceName: "Pixel 9",
                    key: "k1",
                    app: "com.chat",
                    appName: "Chat",
                    title: "Sam",
                    text: "Are you free?",
                    replyAction: "reply-1",
                    replyLabel: "Reply",
                    groupCount: 3,
                    groupIndex: 0,
                    groupExpanded: false
                },
                {
                    deviceId: "dev-1",
                    deviceName: "Pixel 9",
                    key: "k2",
                    app: "com.mail",
                    appName: "Mail",
                    title: "Team",
                    text: "Notes"
                }
            ])

            const repeater = findChild(page, "notificationsRepeater")
            const firstItem = repeater.itemAt(0)
            const secondItem = repeater.itemAt(1)

            // Up and Down arrow keys move focus between notification items.
            firstItem.forceActiveFocus(Qt.TabFocusReason)
            verify(firstItem.activeFocus)
            keyClick(Qt.Key_Down)
            verify(secondItem.activeFocus)
            keyClick(Qt.Key_Up)
            verify(firstItem.activeFocus)

            // Pressing Enter on an app-window-capable notification opens the app.
            keyClick(Qt.Key_Return)
            compare(Mirror.startedApps.length, 1)
            compare(Mirror.startedApps[0].device, "dev-1")
            compare(Mirror.startedApps[0].app, "com.chat")
            // With the notification, so the window opens on its screen (#879).
            compare(Mirror.startedApps[0].notificationKey, "k1")
            // Opening it here counts as looking at it, for the badge.
            compare(NotificationList.markSeenCalls.length, 1)
            compare(NotificationList.markSeenCalls[0].device, "dev-1")
            compare(NotificationList.markSeenCalls[0].key, "k1")

            // Group expand toggle and Clear N emit group actions.
            const toggleBtn = findChild(firstItem, "toggleGroupButton")
            const clearGroupBtn = findChild(firstItem, "clearGroupButton")
            tryVerify(() => toggleBtn.visible && toggleBtn.width > 0, 1000)
            waitForRendering(toggleBtn, 500)
            mouseClick(toggleBtn)
            compare(NotificationList.toggleGroupCalls.length, 1)
            compare(NotificationList.toggleGroupCalls[0], "com.chat")

            mouseClick(clearGroupBtn)
            compare(NotificationList.dismissGroupCalls.length, 1)
            compare(NotificationList.dismissGroupCalls[0].device, "dev-1")
            compare(NotificationList.dismissGroupCalls[0].app, "com.chat")

            // Clicking Reply shows and focuses the inline reply field, and Enter sends.
            const replyBtn = findChild(firstItem, "replyButton")
            const replyInput = findChild(firstItem, "replyInput")
            mouseClick(replyBtn)
            tryVerify(() => firstItem.replying && replyInput.activeFocus, 1000)
            replyInput.text = "Yes, see you soon"
            page.active = false
            compare(findChild(page, "notificationsRepeater").itemAt(0), firstItem)
            page.active = true
            compare(findChild(firstItem, "replyInput").text, "Yes, see you soon")
            replyInput.forceActiveFocus()
            keyClick(Qt.Key_Return)
            compare(NotificationList.replyCalls.length, 1)
            compare(NotificationList.replyCalls[0].device, "dev-1")
            compare(NotificationList.replyCalls[0].key, "k1")
            compare(NotificationList.replyCalls[0].action, "reply-1")
            compare(NotificationList.replyCalls[0].text, "Yes, see you soon")
            compare(firstItem.replying, false)

            // The notification shows someone else by the time the reply is written:
            // it's held once, with whom it goes to now.
            mouseClick(replyBtn)
            tryVerify(() => firstItem.replying && replyInput.activeFocus, 1000)
            replyInput.text = "Love you"
            const changed = findChild(firstItem, "replyChangedLabel")
            compare(changed.visible, false)
            testNotifications.setProperty(0, "title", "Ben")
            tryVerify(() => changed.visible, 1000)
            keyClick(Qt.Key_Return)
            compare(NotificationList.replyCalls.length, 1)
            compare(replyInput.text, "Love you")
            keyClick(Qt.Key_Return)
            compare(NotificationList.replyCalls.length, 2)
            compare(changed.visible, false)
        }

        function test_text_or_call_opens_in_the_app_instead_of_a_mirror_window() {
            setDevices([{ deviceId: "dev-1", name: "Pixel 9", kind: "phone" }])
            page.deviceId = "dev-1"
            AppController.featureStates = ({
                "dev-1:mirroring.app_windows": { state: "available" }
            })
            AppController.capsRevision += 1
            setRows([
                {
                    deviceId: "dev-1",
                    deviceName: "Pixel 9",
                    key: "k1",
                    app: "com.google.android.apps.messaging",
                    appName: "Messages",
                    title: "Sam",
                    text: "Are you free?"
                }
            ])
            const item = findChild(page, "notificationsRepeater").itemAt(0)
            item.forceActiveFocus(Qt.TabFocusReason)

            // Off, or not something the app can show: the phone's app opens.
            Preferences.openNotificationsInApp = true
            keyClick(Qt.Key_Return)
            compare(NotificationList.openInAppCalls.length, 1)
            compare(Mirror.startedApps.length, 1)

            // Shown in the app: no app window.
            NotificationList.opensInApp = true
            keyClick(Qt.Key_Return)
            compare(NotificationList.openInAppCalls.length, 2)
            compare(NotificationList.openInAppCalls[1].device, "dev-1")
            compare(NotificationList.openInAppCalls[1].key, "k1")
            compare(Mirror.startedApps.length, 1)
            // Either way it counts as looked at.
            compare(NotificationList.markSeenCalls.length, 2)
        }

        function test_text_opens_in_the_app_where_app_windows_are_unavailable() {
            setDevices([{ deviceId: "dev-1", name: "Pixel 9", kind: "phone" }])
            page.deviceId = "dev-1"
            // No app windows (Basic mode, or mirroring off): only Messages can open it.
            AppController.featureStates = ({})
            AppController.capsRevision += 1
            setRows([
                {
                    deviceId: "dev-1",
                    deviceName: "Pixel 9",
                    key: "k1",
                    app: "com.google.android.apps.messaging",
                    appName: "Messages",
                    title: "Sam",
                    text: "Are you free?"
                }
            ])
            const item = findChild(page, "notificationsRepeater").itemAt(0)
            item.forceActiveFocus(Qt.TabFocusReason)

            Preferences.openNotificationsInApp = true
            NotificationList.opensInApp = false
            verify(!item.clickable)
            keyClick(Qt.Key_Return)
            compare(NotificationList.openInAppCalls.length, 0)

            NotificationList.opensInApp = true
            // Re-read: the phone's features changed.
            AppController.capsRevision += 1
            tryVerify(() => item.clickable, 1000)
            keyClick(Qt.Key_Return)
            compare(NotificationList.openInAppCalls.length, 1)
            compare(Mirror.startedApps.length, 0)

            // Off again: not clickable here.
            Preferences.openNotificationsInApp = false
            tryVerify(() => !item.clickable, 1000)
        }

        function test_mark_as_read_action_button_runs_action_without_opening_app() {
            setDevices([{ deviceId: "dev-1", name: "Pixel 9", kind: "phone" }])
            page.deviceId = "dev-1"
            AppController.featureStates = ({
                "dev-1:mirroring.app_windows": { state: "available" }
            })
            AppController.capsRevision += 1
            setRows([
                {
                    deviceId: "dev-1",
                    deviceName: "Pixel 9",
                    key: "0|com.whatsapp|1|null|10123",
                    app: "com.whatsapp",
                    appName: "WhatsApp",
                    title: "Sam",
                    text: "Are you free?",
                    actions: JSON.stringify([{ id: "1:read", title: "Mark as read" }]),
                    replyAction: "0:reply",
                    replyLabel: "Reply"
                }
            ])

            const repeater = findChild(page, "notificationsRepeater")
            const firstItem = repeater.itemAt(0)
            let markReadBtn = null
            function findButton(obj) {
                if (!obj || markReadBtn) return
                if (obj.text === "Mark as read" && typeof obj.clicked === "function") {
                    markReadBtn = obj
                    return
                }
                const kids = obj.children || []
                for (let i = 0; i < kids.length; i++) findButton(kids[i])
            }
            findButton(firstItem)
            verify(markReadBtn !== null, "Mark as read button rendered")
            tryVerify(() => markReadBtn.visible && markReadBtn.width > 0 && markReadBtn.height > 0, 1000)
            waitForRendering(markReadBtn, 500)

            mouseClick(markReadBtn)
            compare(NotificationList.runActionCalls.length, 1)
            compare(NotificationList.runActionCalls[0].device, "dev-1")
            compare(NotificationList.runActionCalls[0].key, "0|com.whatsapp|1|null|10123")
            compare(NotificationList.runActionCalls[0].action, "1:read")
            compare(Mirror.startedApps.length, 0)
        }
    }
}
