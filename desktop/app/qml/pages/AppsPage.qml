// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// Apps: every app on the phone, to open one in a window of its own on this PC
// (Elevated: the phone runs it on a display of its own). Searchable; Enter
// opens the first match. Apps already open here are marked. With Elevated,
// the same page looks after the phone's apps (#762): App info, Force stop,
// Clear storage, Turn off and on, even on phones that can't open apps in
// windows (Android Go). Dropping .apk files on it installs them. System apps
// lists every app on the phone, preinstalled ones too, to remove (keeping
// their data or not) and restore them. Apps can be hidden from the page and
// turned-off apps left out, both for each phone (#1606), or hidden on every
// phone at once (#1628). While they're shown, hidden and turned-off apps have
// groups of their own after All apps (#1745). Pinned apps are put
// in order by dragging, or from an app's menu and the keyboard (#1623), for
// each phone or the same on all of them (#1628).
Item {
    id: page
    property bool active: false
    property string deviceId
    property string deviceName

    readonly property var feature: AppController.capsRevision >= 0 && deviceId.length > 0
        ? AppController.featureState(deviceId, "mirroring.app_windows") : ({})
    // Opening apps in windows of their own.
    readonly property bool canOpen: feature.state === "available" || feature.state === "partial"
    readonly property var manageFeature: AppController.capsRevision >= 0 && deviceId.length > 0
        ? AppController.featureState(deviceId, "mirroring.app_manage") : ({})
    // Looking after the phone's apps (#762).
    readonly property bool canManage: manageFeature.state === "available"
    readonly property bool available: canOpen || canManage
    readonly property var listAllFeature: AppController.capsRevision >= 0 && deviceId.length > 0
        ? AppController.featureState(deviceId, "mirroring.app_list_all") : ({})
    // Every app on the phone, and removing and restoring them (#762).
    readonly property bool canListAll: canManage && listAllFeature.state === "available"
    // System apps: the page lists every app instead. For this visit only, never saved.
    property bool showAll: false
    readonly property bool listingAll: showAll && canListAll

    readonly property var apps: {
        if (Mirror.appsDevice !== deviceId)
            return []
        try { return JSON.parse(Mirror.apps) } catch (e) { return [] }
    }
    // The phone's own desktop in a window: turned on in Settings, and only where the phone has one.
    readonly property bool canDesktop: Preferences.phoneDesktop && canOpen && AppController.capsRevision >= 0
        && Mirror.offersDesktop(deviceId)
    readonly property var allApps: {
        if (Mirror.appsDevice !== deviceId)
            return []
        try { return JSON.parse(Mirror.allApps) } catch (e) { return [] }
    }
    // What the full list says of each of the main user's apps, once it's loaded.
    readonly property var allByPkg: {
        const byPkg = {}
        allApps.forEach(a => byPkg[a.pkg] = a)
        return byPkg
    }
    readonly property var recent: {
        if (Mirror.appsDevice !== deviceId)
            return []
        try { return JSON.parse(Mirror.recentApps) } catch (e) { return [] }
    }
    function appKey(app) { return app ? (app.key || app.pkg || "") : "" }
    // Parsed once, and apart from the lists so an icon arriving doesn't rebuild cells.
    readonly property var hdIcons: {
        if (Mirror.appsDevice !== deviceId || !Mirror.appIcons)
            return ({})
        try { return JSON.parse(Mirror.appIcons) } catch (e) { return ({}) }
    }
    // Empty until the listed apps are this phone's.
    readonly property string iconDevice: Mirror.appsDevice === deviceId ? deviceId : ""
    readonly property var recentShown: recent.filter(a => page.kept(a))
    // Packages with a window open on this PC.
    readonly property var openPkgs: {
        try {
            const open = {}
            JSON.parse(Mirror.windows).forEach(w => {
                const k = w.appKey || w.pkg
                if (w.device === page.deviceId && w.app && k && w.phase !== "ended")
                    open[k] = true
            })
            return open
        } catch (e) {
            return ({})
        }
    }
    // Apps pinned to the top (#477), in the user's order (#1623); a new pin goes last.
    readonly property var pinnedPkgs: {
        Preferences.pinsRevision
        try { return JSON.parse(Preferences.pinnedApps(deviceId)) } catch (e) { return [] }
    }
    readonly property var pinned: pinnedPkgs.map(key => apps.find(a => page.appKey(a) === key))
        .filter(a => a !== undefined && page.kept(a))
    // Whether every phone has the same pins, in the same order (#1628).
    readonly property bool pinsEverywhere: {
        Preferences.pinsRevision
        return Preferences.pinsAppsEverywhere()
    }
    function isPinned(app) { return app && pinnedPkgs.indexOf(appKey(app)) >= 0 }
    // Its place among the pinned apps on show, or -1.
    function pinnedIndex(app) {
        const key = appKey(app)
        return key.length > 0 ? pinned.findIndex(a => page.appKey(a) === key) : -1
    }
    // Moves the pinned app at `from` to place `to` of the ones on show, once
    // the key or pointer handler that asked has returned. Keyboard focus
    // follows it with `keepFocus`.
    function movePinned(from, to, keepFocus) {
        if (from < 0 || to < 0 || from >= pinned.length || to >= pinned.length)
            return
        const key = appKey(pinned[from])
        const target = appKey(pinned[to])
        Qt.callLater(() => {
            if (from !== to)
                Preferences.movePinnedApp(page.deviceId, key, target)
            if (keepFocus)
                Qt.callLater(() => page.pinnedFocusRequested(key))
        })
    }
    signal pinnedFocusRequested(string key)
    // A pinned app is being dragged, over whatever is below its row.
    property bool draggingPin: false
    // This phone's groups of apps that open together (#1085).
    readonly property var appGroups: {
        Preferences.pinsRevision
        try { return JSON.parse(Preferences.appGroups()).filter(g => g.device === deviceId) } catch (e) { return [] }
    }
    // Apps hidden from the page (#1606), kept for each phone.
    readonly property var hiddenKeys: {
        Preferences.pinsRevision
        try { return JSON.parse(Preferences.hiddenApps(deviceId)) } catch (e) { return [] }
    }
    // Whether hiding an app, or showing it again, applies to every phone (#1628).
    readonly property bool hidesEverywhere: {
        Preferences.pinsRevision
        return Preferences.hidesAppsEverywhere()
    }
    function isHidden(app) { return !!app && hiddenKeys.indexOf(appKey(app)) >= 0 }
    // Turned-off apps are shown unless the user leaves them out, as they always were.
    readonly property bool hideOff: {
        Preferences.pinsRevision
        return deviceId.length > 0 && Preferences.hideOffApps(deviceId)
    }
    // Hidden apps shown again for this visit, to unhide them. Never saved.
    property bool showHidden: false
    // How many of the phone's apps are hidden.
    readonly property int hiddenCount: apps.filter(a => page.isHidden(a)).length
    // Whether the page lists `app`: not hidden (unless they're shown), and
    // not turned off while those are left out.
    function kept(app) {
        return !!app && (showHidden || !isHidden(app)) && !(hideOff && app.off === true)
    }
    // Chinese names also match their pinyin (search.rs).
    readonly property string query: search.text.trim()
    // System apps lists every app on the phone, hidden ones too.
    readonly property var listed: listingAll ? allApps : apps.filter(a => page.kept(a))
    readonly property var matching: query.length === 0 ? listed
        : listed.filter(a => AppController.textMatches(query, a.pkg, a.label))
    // The groups the page shows them in, in order (#1745): the usual apps, then
    // the hidden ones, then the turned-off ones. One that's both is with the
    // turned-off ones (#1770), and a group with nothing in it isn't there. System apps
    // is a single list.
    readonly property var sections: {
        if (listingAll)
            return [{ key: "", apps: matching }]
        const usual = [], hidden = [], off = []
        matching.forEach(a => (a.off === true ? off : page.isHidden(a) ? hidden : usual).push(a))
        return [{ key: "", apps: usual }, { key: "hidden", apps: hidden }, { key: "off", apps: off }]
            .filter(s => s.apps.length > 0)
    }
    // The grid holds the first group, whichever it is; the others follow it.
    readonly property string leadKey: sections.length > 0 ? sections[0].key : ""
    // The apps in the order they show.
    readonly property var shown: sections.reduce((all, s) => all.concat(s.apps), [])
    function sectionIndex(key) { return sections.findIndex(s => s.key === key) }
    // The apps of a group that follows the grid; none for the one in it.
    function followingApps(key) {
        const at = sectionIndex(key)
        return at > 0 ? sections[at].apps : []
    }
    function groupTitle(key) {
        return key === "hidden" ? qsTr("Hidden", "Apps page heading: the apps hidden from this page")
            : key === "off" ? qsTr("Turned off", "Apps page heading: the apps turned off on the phone")
            : qsTr("All apps")
    }
    // An app as a row of a SyncModel.
    function modelRows(list) { return list.map(a => Object.assign({ id: appKey(a) }, a)) }
    SyncModel { id: gridApps }
    SyncModel { id: systemApps }
    SyncModel { id: recentRows }
    onRecentShownChanged: recentRows.sync(modelRows(recentShown))
    // What the lists show now. The same search, view and phone: what changed
    // moves; for another one the apps are just there, at each letter.
    property string shownFor: ""
    property bool livens: false
    function syncApps() {
        const now = JSON.stringify([deviceId, query, listingAll, leadKey])
        livens = shownFor === now && active && gridApps.count + systemApps.count > 0
        shownFor = now
        gridApps.sync(listingAll || sections.length === 0 ? [] : modelRows(sections[0].apps))
        systemApps.sync(listingAll ? modelRows(shown) : [])
    }
    // Tab and Shift+Tab go through the apps in the order they show, from one
    // group into the next, and bring the app into view. False at either end,
    // where the usual order takes over.
    function stepFocus(section, index, by) {
        let s = section
        let i = index + by
        if (s < 0 || s >= sections.length)
            return false
        if (i >= sections[s].apps.length) {
            s++
            i = 0
        } else if (i < 0) {
            s--
            i = s >= 0 ? sections[s].apps.length - 1 : 0
        }
        if (s < 0 || s >= sections.length)
            return false
        let cell = null
        if (s === 0) {
            grid.positionViewAtIndex(i, GridView.Contain)
            grid.forceLayout()
            cell = grid.itemAtIndex(i)
        } else {
            cell = (sections[s].key === "hidden" ? hiddenGroup : offGroup).cellAt(i)
        }
        if (!cell)
            return false
        cell.forceActiveFocus(by > 0 ? Qt.TabFocusReason : Qt.BacktabFocusReason)
        return true
    }
    onShownChanged: syncApps()
    readonly property string loadState: Mirror.appsDevice !== deviceId ? ""
        : (listingAll ? Mirror.allAppsState : Mirror.appsState)
    function reload() {
        if (listingAll)
            Mirror.loadAllApps(deviceId)
        else
            Mirror.loadApps(deviceId)
    }

    // Whether `app` opens in a window: not where the phone can't, not while
    // it's turned off or removed, and not without an icon on the phone.
    function opens(app) {
        return canOpen && !!app && app.off !== true && app.removed !== true && app.noLauncher !== true
    }
    function launch(app) {
        Mirror.startApp(deviceId, appKey(app), app.label)
    }
    readonly property bool needsElevated: !!feature && feature.action === "raisePower" && feature.target === "elevated"
    // Looked for again whenever the page shows it, as adb may have come since.
    readonly property bool looksForAdb: needsElevated && visible
    onLooksForAdbChanged: if (looksForAdb) PhoneInstall.lookForAdb()
    readonly property bool adbMissing: {
        if (!needsElevated)
            return false
        try { return JSON.parse(PhoneInstall.state).adbMissing === true } catch (e) { return false }
    }
    function getAdb() { AppController.triggerHighlight("settings:install_phone") }
    // Why apps don't open in windows now, in a line (#528).
    readonly property string whyNoWindows: {
        const f = feature || {}
        if (Iphone.out(f))
            return Iphone.words(f, "mirroring.app_windows")
        if (f.reason === "notOnThisDevice")
            return qsTr("Opening apps in windows isn't supported on this phone.")
        if (String(f.reason || "").startsWith("android:"))
            return qsTr("Opening apps in windows needs Android %1 or newer on the phone.").arg(Format.digits(f.reason.slice(8)))
        // Over a cable, Elevated starts only with adb on this PC (#1250).
        if (needsElevated)
            return qsTr("Opening apps in windows needs Elevated on the phone.")
                + (adbMissing ? " " + qsTr("To start it over a USB cable, this PC also needs adb.") : "")
        return f.reason || qsTr("Set up Wireless debugging in NectarLink on the phone to open its apps here.")
    }
    // How many times a tap was turned away since the page opened: the note says why.
    property int windowsNoteNudges: 0
    // A tap: opens the app; a turned-off app offers turning it on; where apps
    // can't open in windows, the note above the apps says why (#528) rather
    // than a tap turning into the app's menu.
    function activate(app) {
        if (!app)
            return
        if (opens(app))
            launch(app)
        else if (canManage && (app.off === true || app.removed === true || app.noLauncher === true || listingAll))
            showActions(app)
        else if (!canOpen)
            windowsNoteNudges++
    }

    // An app's other actions: right-click, the Menu key, or a long press.
    property var actionApp: null
    // Whether that app already has a shortcut: then the menu takes it away (#370).
    property bool actionHasShortcut: false
    // The menu was opened from the keyboard: focus goes back to a pinned app it moves.
    property bool actionByKeyboard: false
    // Its place in the pinned row, for moving it (#1623); -1 while that row isn't on show.
    readonly property int actionPinnedAt: listingAll || query.length > 0 ? -1 : pinnedIndex(actionApp)
    // The action waiting for its second press: "uninstall", "remove", "clear_data" or "off".
    property string confirming: ""
    // Uninstalling or removing the app in the sheet keeps its data on the phone (#762).
    property bool keepData: false
    // Whether windows of the app in the sheet go on with what it has open on the phone, where the phone can do that.
    property bool actionContinues: false
    readonly property bool canContinue: AppController.capsRevision >= 0 && deviceId.length > 0
        && Mirror.canContinueOpen(deviceId)
    readonly property var uninstallFeature: AppController.capsRevision >= 0 && deviceId.length > 0
        ? AppController.featureState(deviceId, "mirroring.app_uninstall") : ({})
    readonly property bool canUninstall: uninstallFeature.state === "available"
    // Looking after an app is for the phone's main user, like uninstalling.
    readonly property bool actionManageable: canManage && !!actionApp && !(actionApp.userId > 0)
    // The app in the sheet as the full list knows it, where it's loaded: whether it came with the phone.
    readonly property var actionInfo: !actionApp ? null
        : (actionApp.userId > 0 ? actionApp : (allByPkg[actionApp.pkg] || actionApp))
    readonly property bool actionSystem: !!actionInfo && actionInfo.system === true
    readonly property bool actionRemoved: !!actionInfo && actionInfo.removed === true
    readonly property bool actionOff: !!actionApp && actionApp.off === true && !actionRemoved
    function showActions(app, byKeyboard) {
        actionApp = app
        actionByKeyboard = byKeyboard === true
        actionHasShortcut = canOpen && Mirror.appShortcutsSupported() && Mirror.hasAppShortcut(deviceId, appKey(app))
        actionContinues = Mirror.continuesOpen(deviceId, appKey(app))
        confirming = ""
        keepData = false
        appActions.open()
    }
    // Does `action` to the app in the sheet; one that loses something waits for a second press.
    function manage(action, needsConfirm) {
        if (needsConfirm && confirming !== action) {
            confirming = action
            return
        }
        const app = actionApp
        appActions.close()
        Mirror.manageApp(deviceId, app.pkg, app.label, action)
    }
    // Android's own apps and Google's services, which other apps lean on.
    function othersRelyOn(app) {
        const pkg = app ? (app.pkg || "") : ""
        return pkg === "com.android.vending" || pkg.indexOf("com.google.android.gms") === 0
            || pkg.indexOf("com.android.") === 0
    }

    // Files from a drop or a picker, as strings, and whether any is an app.
    function urlStrings(urls) {
        const out = []
        for (let i = 0; i < urls.length; i++)
            out.push(urls[i].toString())
        return out
    }
    function hasApk(urls) { return urlStrings(urls).some(u => /\.apk$/i.test(u)) }
    // Sends the dropped files to the phone's installer when any is an app; false leaves the drop alone.
    function installDropped(urls) {
        if (deviceId.length === 0 || !hasApk(urls))
            return false
        Mirror.installApks(deviceId, urlStrings(urls))
        return true
    }

    // Loads the list the first time the page shows for a phone; Refresh reloads it.
    function loadIfNeeded() {
        if (!active || !available || deviceId.length === 0)
            return
        if (Mirror.appsDevice !== deviceId || Mirror.appsState === "" || Mirror.appsState === "failed")
            Mirror.loadApps(deviceId)
    }
    onActiveChanged: if (active) { loadIfNeeded(); search.forceActiveFocus() }
    onDeviceIdChanged: {
        // An app's menu was about the phone before: what's pressed in it would go to this one.
        appActions.close()
        groupSheet.close()
        confirming = ""
        search.text = ""
        showAll = false
        showHidden = false
        loadIfNeeded()
    }
    onHiddenCountChanged: if (hiddenCount === 0) showHidden = false
    // The full list loads when System apps turns on, and again on Refresh.
    onListingAllChanged: if (listingAll && active) Mirror.loadAllApps(deviceId)
    onAvailableChanged: loadIfNeeded()
    Component.onCompleted: {
        if (looksForAdb)
            PhoneInstall.lookForAdb()
        recentRows.sync(modelRows(recentShown))
        syncApps()
        loadIfNeeded()
    }

    // The More menu's entries (#1606).
    function viewEntries() {
        const list = [
            { key: "off", label: qsTr("Show turned-off apps"), icon: Icons.toggleOff, checked: !hideOff },
            { key: "hidden", label: hiddenCount > 0 ? qsTr("Show hidden apps (%1)").arg(hiddenCount) : qsTr("Show hidden apps"),
              icon: Icons.eyeOff, checked: showHidden, enabled: hiddenCount > 0 },
            { key: "everywhere", label: qsTr("Hide the same apps on all phones"), icon: Icons.phone, checked: hidesEverywhere },
            { key: "pinsEverywhere", label: qsTr("Pin the same apps on all phones"), icon: Icons.pin, checked: pinsEverywhere }
        ]
        // The whole screen, beside the apps' own shortcuts (#1829).
        if (Mirror.appShortcutsSupported())
            list.push({ key: "screen", label: Qt.platform.os === "windows" ? qsTr("Phone screen on the desktop") : qsTr("Phone screen in the app menu"),
                        icon: Icons.mirror, checked: Mirror.hasAppShortcut(deviceId, "#screen") })
        if (canOpen) {
            list.push({ separator: true })
            list.push({ key: "newGroup", label: qsTr("New app group…"), icon: Icons.plus, enabled: apps.length > 0 })
        }
        return list
    }
    function pickView(key) {
        if (key === "newGroup")
            groupSheet.openFor(null)
        else if (key === "off")
            Preferences.setHideOffApps(deviceId, !hideOff)
        else if (key === "hidden")
            showHidden = !showHidden
        else if (key === "everywhere")
            Preferences.setHidesAppsEverywhere(!hidesEverywhere)
        else if (key === "pinsEverywhere")
            Preferences.setPinsAppsEverywhere(!pinsEverywhere)
        else if (key === "screen" && Mirror.hasAppShortcut(deviceId, "#screen"))
            Mirror.removeAppShortcut(deviceId, "#screen", "")
        else if (key === "screen")
            Mirror.addAppShortcut(deviceId, "#screen", "")
    }

    // An app file sent to the phone, which offers to install it (#442).
    FilePicker {
        id: apkPicker
        what: "install_apk"
        // The phone it was opened for: the page can turn to another one meanwhile.
        property string to: ""
        title: qsTr("Install an app on %1").arg(page.deviceName)
        fileMode: FileDialog.OpenFiles
        nameFilters: [qsTr("Android apps (*.apk)")]
        onAccepted: {
            if (to.length > 0 && selectedFiles.length > 0)
                Mirror.installApks(to, page.urlStrings(selectedFiles))
        }
    }

    // ---- No phone, or opening apps isn't available yet ----
    EmptyState {
        visible: page.deviceId.length === 0 || !page.available
        iconPath: Icons.apps
        title: page.deviceId.length === 0 ? qsTr("Phone apps")
            : Iphone.out(page.feature) ? qsTr("%1's apps stay on it").arg(page.deviceName)
            : qsTr("Open %1's apps here").arg(page.deviceName)
        body: page.deviceId.length === 0
            ? qsTr("Pair your phone to open its apps here.")
            : page.whyNoWindows
        actionText: page.adbMissing ? qsTranslate("DoctorSheet", "Set up USB") : ""
        onAction: page.getAdb()
        LockChip {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: page.deviceId.length > 0 && label.length > 0 && !Iphone.out(page.feature)
            maxWidth: 360
            feature: page.feature
        }
    }

    // ---- The apps ----
    Item {
        id: content
        visible: page.deviceId.length > 0 && page.available
        anchors.fill: parent
        anchors.leftMargin: Theme.contentPadding
        anchors.rightMargin: Theme.contentPadding
        anchors.topMargin: Theme.pageTop

        Row {
            id: toolbar
            width: parent.width
            height: 40
            spacing: 8

            Rectangle {
                width: parent.width - refresh.width - installApk.width - viewMenuButton.width - parent.spacing * 3
                    - (allChip.visible ? allChip.width + parent.spacing : 0)
                    - (openDesktop.visible ? openDesktop.width + parent.spacing : 0)
                height: parent.height
                radius: Theme.graphite ? Theme.radiusSm : height / 2
                color: Theme.graphite ? "transparent" : Theme.pageFill(Theme.surfaceContainerHighest)
                border.width: search.activeFocus ? 2 : (Theme.graphite ? 1 : 0)
                border.color: search.activeFocus ? Theme.primary : Theme.outlineVariant
                Icon {
                    id: searchIcon
                    anchors.left: parent.left
                    anchors.leftMargin: 14
                    anchors.verticalCenter: parent.verticalCenter
                    size: 20
                    name: Icons.search
                    color: Theme.surfaceContentVariant
                }
                Field {
                    id: search
                    objectName: "appsSearch"
                    anchors.left: searchIcon.right
                    anchors.leftMargin: 10
                    anchors.right: parent.right
                    anchors.rightMargin: 14
                    anchors.verticalCenter: parent.verticalCenter
                    Accessible.name: qsTr("Search apps")
                    Keys.onReturnPressed: if (page.shown.length > 0) page.activate(page.shown[0])
                    Keys.onEnterPressed: if (page.shown.length > 0) page.activate(page.shown[0])
                    Keys.onEscapePressed: text = ""
                    hint: qsTr("Search %1's apps").arg(page.deviceName)
                }
            }
            // Every app on the phone, preinstalled ones too (#762).
            Chip {
                id: allChip
                raised: true
                objectName: "systemAppsChip"
                anchors.verticalCenter: parent.verticalCenter
                visible: page.canListAll
                interactive: true
                selected: page.showAll
                iconPath: Icons.apps
                text: qsTr("System apps")
                description: qsTr("Every app on %1, preinstalled ones too").arg(page.deviceName)
                Accessible.checkable: true
                Accessible.checked: page.showAll
                onClicked: page.showAll = !page.showAll
            }
            IconButton {
                id: openDesktop
                objectName: "openDesktop"
                anchors.verticalCenter: parent.verticalCenter
                visible: page.canDesktop
                iconPath: Icons.desktop
                label: qsTr("Open the desktop of %1").arg(page.deviceName)
                onClicked: Mirror.startDesktop(page.deviceId)
            }
            IconButton {
                id: installApk
                anchors.verticalCenter: parent.verticalCenter
                iconPath: Icons.download
                label: qsTr("Install an app (.apk) on %1").arg(page.deviceName)
                onClicked: { apkPicker.to = page.deviceId; apkPicker.open() }
            }
            IconButton {
                id: refresh
                anchors.verticalCenter: parent.verticalCenter
                iconPath: Icons.refresh
                label: qsTr("Refresh")
                enabled: page.loadState !== "loading"
                onClicked: page.reload()
            }
            // What the page lists (#1606): turned-off apps, and hidden ones for now.
            IconButton {
                id: viewMenuButton
                objectName: "appsViewMenuButton"
                anchors.verticalCenter: parent.verticalCenter
                iconPath: Icons.more
                label: qsTr("More")
                onClicked: viewMenu.openAt(viewMenuButton, 0, viewMenuButton.height + 4, page.viewEntries(), false)
            }
        }

        // The phone's apps are listed to look after, but don't open in windows
        // now (#528): says why, and where the rest is. A tap on an app brings it
        // to the eye instead of opening the app's menu.
        Rectangle {
            id: windowsNote
            objectName: "windowsNote"
            anchors.top: toolbar.bottom
            anchors.topMargin: visible ? 12 : 0
            width: parent.width
            visible: !page.canOpen
            height: visible ? noteRow.implicitHeight + 20 : 0
            radius: Theme.radiusMd
            color: Theme.pageFill(Theme.surfaceContainerHigh)
            border.width: Theme.graphite ? 1 : 0
            border.color: Theme.outlineVariant
            Accessible.role: Accessible.StaticText
            Accessible.name: noteText.text
            Row {
                id: noteRow
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                anchors.leftMargin: 14
                anchors.rightMargin: 14
                spacing: 10
                Icon {
                    id: noteIcon
                    anchors.verticalCenter: parent.verticalCenter
                    size: 20
                    name: Icons.info
                    color: Theme.surfaceContentVariant
                }
                Txt {
                    id: noteText
                    objectName: "windowsNoteText"
                    anchors.verticalCenter: parent.verticalCenter
                    width: noteRow.width - noteIcon.width - noteRow.spacing
                        - (noteChip.visible ? noteChip.width + noteRow.spacing : 0)
                        - (noteAdb.visible ? noteAdb.width + noteRow.spacing : 0)
                    wrapMode: Text.WordWrap
                    role: "body"
                    text: page.whyNoWindows + " "
                        + qsTr("Right-click an app for more.")
                }
                LockChip {
                    id: noteChip
                    anchors.verticalCenter: parent.verticalCenter
                    visible: label.length > 0
                    feature: page.feature
                }
                Button {
                    id: noteAdb
                    objectName: "windowsNoteAdb"
                    anchors.verticalCenter: parent.verticalCenter
                    visible: page.adbMissing
                    variant: "tonal"
                    size: "sm"
                    text: qsTranslate("DoctorSheet", "Set up USB")
                    onClicked: page.getAdb()
                }
            }
            // A tap that couldn't open an app draws the eye here.
            SequentialAnimation {
                id: nudge
                NumberAnimation { target: windowsNote; property: "opacity"; to: 0.55; duration: Theme.fadeFast }
                NumberAnimation { target: windowsNote; property: "opacity"; to: 1; duration: Theme.fadeNormal; easing.type: Easing.OutCubic }
            }
            Connections {
                target: page
                function onWindowsNoteNudgesChanged() { nudge.restart() }
            }
        }

        // Loading, failed or empty.
        Column {
            anchors.top: windowsNote.bottom
            anchors.topMargin: 48
            width: parent.width
            visible: page.loadState !== "ready" || page.shown.length === 0
            spacing: 12
            Spinner {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: page.loadState === "loading" || page.loadState === ""
                width: 24; height: 24
            }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                text: page.loadState === "failed" ? (page.listingAll ? Mirror.allAppsError : Mirror.appsError)
                    : page.loadState === "ready" ? (page.query.length > 0 ? qsTr("No apps match.")
                        : (page.listingAll ? qsTr("The phone listed no apps.") : qsTr("No apps to open.")))
                    : qsTr("Getting the phone's apps…")
            }
            Button {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: page.loadState === "failed"
                variant: "tonal"
                size: "sm"
                text: qsTr("Try again")
                onClicked: page.reload()
            }
        }

        ScrollRail { flick: grid }
        GridView {
            id: grid
            objectName: "appsGrid"
            anchors.top: windowsNote.bottom
            anchors.topMargin: 12
            anchors.bottom: parent.bottom
            width: parent.width
            visible: !page.listingAll && page.loadState === "ready" && page.shown.length > 0
            clip: true
            model: gridApps
            cellWidth: Math.floor(width / Math.max(1, Math.floor(width / 120)))
            cellHeight: 116
            boundsBehavior: Flickable.StopAtBounds
            reuseItems: true
            cacheBuffer: 400
            remove: RowLeaves { on: page.livens }

            // Opens at the top, with the pinned and recent rows on show (#1627).
            // The rows above All apps fill in, change and go after the grid is
            // laid out, and a GridView keeps its first app where it was: while
            // the view is at the top it follows the top; scrolled down, it stays.
            property bool atTop: true
            onContentYChanged: atTop = contentY <= originY + 1
            onOriginYChanged: {
                if (atTop)
                    contentY = originY
                else
                    atTop = contentY <= originY + 1
            }

            header: Column {
                id: head
                // What the rows show, not whether they're seen: the page or the
                // grid being hidden mustn't fold them away (#1627).
                readonly property bool rows: page.query.length === 0
                    && (page.recentShown.length > 0 || page.pinned.length > 0 || groupsShown)
                readonly property bool groupsShown: page.query.length === 0 && page.canOpen && page.appGroups.length > 0
                // The grid starts with hidden or turned-off apps, which always
                // have their heading (#1745).
                readonly property bool shown: rows || page.leadKey.length > 0
                width: grid.width
                visible: shown
                height: shown ? implicitHeight : 0
                spacing: 8
                bottomPadding: 8

                Txt {
                    visible: head.groupsShown
                    width: parent.width
                    role: "label"
                    muted: true
                    text: qsTr("Groups")
                }
                Flow {
                    objectName: "appGroupsRow"
                    visible: head.groupsShown
                    width: parent.width
                    spacing: 8
                    Repeater {
                        model: head.groupsShown ? page.appGroups : []
                        delegate: GroupCard {}
                    }
                }
                Divider { width: grid.width; visible: head.groupsShown && (page.pinned.length > 0 || page.recentShown.length > 0) }
                Txt {
                    visible: head.rows && page.pinned.length > 0
                    width: parent.width
                    role: "label"
                    muted: true
                    text: qsTr("Pinned")
                }
                PinnedApps {
                    objectName: "pinnedApps"
                    visible: head.rows && page.pinned.length > 0
                    width: parent.width
                }
                Divider { width: grid.width; visible: head.rows && page.pinned.length > 0 && page.recentShown.length > 0 }
                Txt {
                    visible: head.rows && page.recentShown.length > 0
                    width: parent.width
                    role: "label"
                    muted: true
                    text: qsTr("Recent")
                }
                Row {
                    visible: head.rows && page.recentShown.length > 0
                    width: parent.width
                    clip: true
                    spacing: 0
                    Glides {}
                    Repeater {
                        model: recentRows
                        delegate: AppCell {
                            required property string json
                            app: JSON.parse(json)
                            width: grid.cellWidth
                        }
                    }
                }
                Divider { width: grid.width; visible: head.rows }
                Txt {
                    objectName: "leadHeading"
                    width: parent.width
                    topPadding: 4
                    role: "label"
                    muted: true
                    text: page.groupTitle(page.leadKey)
                    Accessible.role: Accessible.Heading
                    Accessible.name: text
                }
            }

            delegate: AppCell {
                Glide { id: cellGlide; moves: page.livens }
                GridView.onAdd: if (page.livens) cellGlide.come(0, Theme.rowTravel)
                GridView.onPooled: cellGlide.aside(index < 0)
                GridView.onReused: cellGlide.anew()
                required property string json
                required property int index
                app: JSON.parse(json)
                section: 0
                place: index
                width: grid.cellWidth
            }

            // Room for the groups that follow the grid's apps.
            footer: Item {
                width: grid.width
                height: groups.height
            }
        }

        // The hidden and turned-off apps after the grid's (#1745). They scroll
        // with the grid, in the room its footer keeps, but aren't in it: a view
        // makes its footer before its apps, so Tab and screen readers would
        // come to these first.
        Item {
            id: groups
            objectName: "appGroups"
            parent: grid
            width: grid.width
            height: offGroup.y + offGroup.height
            // Right after the grid's last row, wherever the view counts from.
            y: grid.originY + (grid.headerItem ? grid.headerItem.height : 0)
                + Math.ceil(grid.count / columns) * grid.cellHeight - grid.contentY
            readonly property int columns: Math.max(1, Math.floor(grid.width / Math.max(1, grid.cellWidth)))
            z: page.draggingPin ? -1 : 0

            AppGroup {
                id: hiddenGroup
                objectName: "hiddenGroup"
                key: "hidden"
            }
            AppGroup {
                id: offGroup
                objectName: "offGroup"
                key: "off"
                y: hiddenGroup.height
            }
        }

        // System apps: every app on the phone, one a row, with its package
        // name and what state it's in (#762).
        ScrollRail { flick: allList }
        ListView {
            id: allList
            objectName: "allAppsList"
            anchors.top: windowsNote.bottom
            anchors.topMargin: 12
            anchors.bottom: parent.bottom
            width: parent.width
            visible: page.listingAll && page.loadState === "ready" && page.shown.length > 0
            clip: true
            model: systemApps
            boundsBehavior: Flickable.StopAtBounds
            reuseItems: true
            cacheBuffer: 600
            remove: RowLeaves { on: page.livens }
            delegate: AppRow {
                Glide { id: rowGlide; moves: page.livens }
                ListView.onAdd: if (page.livens) rowGlide.come(0, Theme.rowTravel)
                required property int index
                ListView.onPooled: rowGlide.aside(index < 0)
                ListView.onReused: rowGlide.anew()
                required property string json
                app: JSON.parse(json)
                width: allList.width
            }
        }

        // .apk files dropped anywhere on the page go to the phone's installer (#762).
        DropArea {
            id: apkDrop
            anchors.fill: parent
            enabled: page.deviceId.length > 0 && page.available
            onEntered: (drag) => drag.accepted = drag.hasUrls && page.hasApk(drag.urls)
            onDropped: (drag) => {
                if (drag.hasUrls && page.installDropped(drag.urls))
                    drag.accept(Qt.CopyAction)
            }
        }
        Rectangle {
            id: dropHint
            anchors.fill: parent
            radius: Theme.radiusXl
            visible: opacity > 0
            opacity: apkDrop.containsDrag ? 1 : 0
            Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
            color: Qt.rgba(Theme.primaryContainer.r, Theme.primaryContainer.g, Theme.primaryContainer.b, 0.92)
            border.width: 2
            border.color: Theme.primary
            Column {
                anchors.centerIn: parent
                spacing: 8
                Icon {
                    anchors.horizontalCenter: parent.horizontalCenter
                    name: Icons.download
                    stroke: 1.6
                    size: Theme.icon2xl
                    color: Theme.primaryContainerContent
                }
                Txt {
                    anchors.horizontalCenter: parent.horizontalCenter
                    role: "headline"
                    color: Theme.primaryContainerContent
                    text: qsTr("Drop to install on %1").arg(page.deviceName)
                }
            }
        }
    }

    // A group of apps (#1085): a click opens them all; the pencil, a right-click
    // or the Menu key changes it.
    component GroupCard: Item {
        id: card
        required property var modelData
        readonly property var firstApps: modelData.apps.slice(0, 4)
            .map(key => page.apps.find(a => page.appKey(a) === key) || { key: key, label: key, icon: "" })
        objectName: "appGroup_" + modelData.id
        width: Math.min(grid.width, cardRow.implicitWidth + 16)
        height: 48
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: qsTr("Open the group %1").arg(modelData.name)
        Accessible.onPressAction: Mirror.openAppGroup(modelData.id)
        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                if (!event.isAutoRepeat)
                    Mirror.openAppGroup(modelData.id)
                event.accepted = true
            } else if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier))) {
                groupSheet.openFor(modelData)
                event.accepted = true
            }
        }
        Rectangle {
            anchors.fill: parent
            radius: Theme.radiusMd
            color: Theme.graphite ? "transparent" : Theme.pageFill(Theme.surfaceContainerHigh)
            border.width: Theme.focusVisible(card) ? 2 : (Theme.graphite ? 1 : 0)
            border.color: Theme.focusVisible(card) ? Theme.primary : Theme.outlineVariant
        }
        Rectangle {
            anchors.fill: parent
            radius: Theme.radiusMd
            color: Theme.surfaceContent
            opacity: cardTap.pressed ? 0.12 : (cardHover.hovered ? 0.06 : 0)
        }
        Row {
            id: cardRow
            x: 8
            anchors.verticalCenter: parent.verticalCenter
            spacing: 10
            Row {
                id: cardIcons
                anchors.verticalCenter: parent.verticalCenter
                spacing: 4
                Repeater {
                    model: card.firstApps
                    delegate: AppIcon {
                        required property var modelData
                        width: 28; height: 28
                        sourcePixels: 56
                        base: modelData.icon || ""
                        sharp: page.hdIcons[page.appKey(modelData)] || ""
                        name: modelData.label || ""
                        device: page.iconDevice
                        appKey: page.appKey(modelData)
                    }
                }
            }
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                width: Math.min(implicitWidth, Math.max(60, grid.width - cardIcons.width - editGroup.width - 36))
                role: "body"
                text: card.modelData.name
                elide: Text.ElideRight
                Accessible.ignored: true
            }
            IconButton {
                id: editGroup
                objectName: "editAppGroup_" + card.modelData.id
                anchors.verticalCenter: parent.verticalCenter
                compact: true
                iconPath: Icons.edit
                label: qsTr("Edit %1").arg(card.modelData.name)
                onClicked: groupSheet.openFor(card.modelData)
            }
        }
        HoverHandler { id: cardHover; cursorShape: Qt.PointingHandCursor }
        TapHandler { id: cardTap; onTapped: Mirror.openAppGroup(card.modelData.id); onLongPressed: groupSheet.openFor(card.modelData) }
        TapHandler { acceptedButtons: Qt.RightButton; onTapped: groupSheet.openFor(card.modelData) }
    }

    // The pinned apps, in rows as wide as the grid's (#1623). A mouse, pen or
    // touchpad drags one to a new place while the others make room; a finger
    // scrolls the page, and moves one from its menu.
    component PinnedApps: Item {
        id: pins
        readonly property bool rtl: LayoutMirroring.enabled
        readonly property int count: page.pinned.length
        readonly property int columns: Math.max(1, Math.floor(width / Math.max(1, grid.cellWidth)))
        // The app being dragged (its place in the row), and where it is.
        property int dragFrom: -1
        // The drag has its own movement: the apps glide only outside it, also
        // the one that's let go, from where it was to its place.
        property bool dragging: false
        function endDrag() {
            dragging = false
            dragFrom = -1
        }
        SyncModel { id: pinRows }
        Component.onCompleted: pinRows.sync(page.modelRows(page.pinned))
        onDragFromChanged: page.draggingPin = dragFrom >= 0
        property point dragAt: Qt.point(0, 0)
        property point dragGrab: Qt.point(0, 0)
        readonly property int dragTo: dragFrom < 0 ? -1 : dropIndex(dragAt.x, dragAt.y)
        height: Math.ceil(count / columns) * grid.cellHeight
        // A dragged app passes over the rows below.
        z: dragFrom >= 0 ? 1 : 0

        function slotX(slot) {
            const x = (slot % columns) * grid.cellWidth
            return rtl ? width - grid.cellWidth - x : x
        }
        function slotY(slot) { return Math.floor(slot / columns) * grid.cellHeight }
        // The place nearest to an app drawn at (x, y).
        function dropIndex(x, y) {
            const across = rtl ? width - grid.cellWidth - x : x
            const column = Math.max(0, Math.min(columns - 1, Math.round(across / grid.cellWidth)))
            const row = Math.max(0, Math.round(y / grid.cellHeight))
            return Math.max(0, Math.min(count - 1, row * columns + column))
        }
        // Where the app at `index` goes while the one at `from` is over place `to`.
        function slotDuringDrag(index, from, to) {
            if (from < 0 || index === from)
                return index
            if (from < to && index > from && index <= to)
                return index - 1
            if (from > to && index >= to && index < from)
                return index + 1
            return index
        }
        function dragTowards(scenePos) {
            const at = pins.mapFromItem(null, scenePos.x, scenePos.y)
            dragAt = Qt.point(at.x - dragGrab.x, at.y - dragGrab.y)
        }

        Shortcut {
            sequence: "Esc"
            enabled: pins.dragFrom >= 0
            onActivated: pins.endDrag()
        }
        Connections {
            target: page
            // The apps changed under a drag: its places mean something else now.
            function onPinnedChanged() {
                pins.endDrag()
                pinRows.sync(page.modelRows(page.pinned))
            }
            function onPinnedFocusRequested(key) {
                for (let i = 0; i < pinRepeater.count; ++i) {
                    const it = pinRepeater.itemAt(i)
                    if (it && page.appKey(it.app) === key)
                        it.forceActiveFocus(Qt.TabFocusReason)
                }
            }
        }
        Repeater {
            id: pinRepeater
            model: pinRows
            delegate: AppCell {
                id: pin
                required property string json
                required property int index
                readonly property int slot: pins.slotDuringDrag(index, pins.dragFrom, pins.dragTo)
                objectName: "pinnedApp_" + index
                app: JSON.parse(json)
                Glide { objectName: "pinGlide"; moves: !pins.dragging }
                width: grid.cellWidth
                movable: pins.count > 1
                lifted: pins.dragFrom === index
                x: lifted ? pins.dragAt.x : pins.slotX(slot)
                y: lifted ? pins.dragAt.y : pins.slotY(slot)
                z: lifted ? 2 : 1
                Behavior on x {
                    enabled: !Theme.reduceMotion && !pin.lifted && pins.dragging
                    NumberAnimation { duration: 160; easing.type: Easing.OutCubic }
                }
                Behavior on y {
                    enabled: !Theme.reduceMotion && !pin.lifted && pins.dragging
                    NumberAnimation { duration: 160; easing.type: Easing.OutCubic }
                }
                onMoveRequested: (by) => page.movePinned(index, index + by, true)
                onDragStarted: (scenePress, scenePos) => {
                    const at = pins.mapFromItem(null, scenePress.x, scenePress.y)
                    pins.dragGrab = Qt.point(at.x - pins.slotX(index), at.y - pins.slotY(index))
                    pins.dragTowards(scenePos)
                    pins.dragging = true
                    pins.dragFrom = index
                }
                onDragMoved: (scenePos) => {
                    if (pins.dragFrom === index)
                        pins.dragTowards(scenePos)
                }
                onDragFinished: (scenePos, cancelled) => {
                    if (pins.dragFrom !== index)
                        return
                    const to = pins.dragTo
                    pins.endDrag()
                    // Let go away from the pinned apps: nothing moves.
                    const at = pins.mapFromItem(null, scenePos.x, scenePos.y)
                    if (!cancelled && at.x >= -24 && at.x <= pins.width + 24
                            && at.y >= -24 && at.y <= pins.height + 24)
                        page.movePinned(index, to, false)
                }
            }
        }
    }

    // A group of apps after the grid's (#1745): a line, its heading, and its
    // apps in the grid's own columns. Like the grid, it builds only the ones in
    // or near the view.
    component AppGroup: Item {
        id: group
        required property string key
        readonly property var apps: page.followingApps(key)
        readonly property int section: page.sectionIndex(key)
        readonly property bool rtl: LayoutMirroring.enabled
        readonly property real cellsTop: heading.y + heading.height + 8
        // By its apps, not by whether it's seen, like the grid's header (#1627).
        readonly property bool shown: apps.length > 0
        width: groups.width
        height: shown ? cellsTop + Math.ceil(rows.count / groups.columns) * grid.cellHeight : 0
        visible: shown

        // The app at `index`, scrolled into view.
        function cellAt(index) {
            const slot = slots.itemAt(index)
            if (!slot)
                return null
            const top = groups.y + group.y + slot.y
            if (top < 0)
                grid.contentY += top
            else if (top + slot.height > grid.height)
                grid.contentY += top + slot.height - grid.height
            return slot.item
        }

        onAppsChanged: rows.sync(page.modelRows(apps))
        Component.onCompleted: rows.sync(page.modelRows(apps))
        SyncModel { id: rows }

        Divider { y: 8; width: parent.width }
        Txt {
            id: heading
            y: 21
            width: parent.width
            role: "label"
            muted: true
            text: page.groupTitle(group.key)
            Accessible.role: Accessible.Heading
            Accessible.name: text
        }
        Repeater {
            id: slots
            model: rows
            delegate: Loader {
                id: slot
                required property string json
                required property int index
                readonly property int column: index % groups.columns
                readonly property real inView: groups.y + group.y + y
                width: grid.cellWidth
                height: grid.cellHeight
                x: (group.rtl ? groups.columns - 1 - column : column) * width
                y: group.cellsTop + Math.floor(index / groups.columns) * height
                active: inView < grid.height + grid.cacheBuffer && inView + height > -grid.cacheBuffer
                sourceComponent: AppCell {
                    app: JSON.parse(slot.json)
                    section: group.section
                    place: slot.index
                    width: slot.width
                }
            }
        }
    }

    component AppCell: Item {
        id: cell
        property var app: ({})
        // Its group on the page and its place in it, for Tab; -1 in the pinned
        // and recent rows.
        property int section: -1
        property int place: -1
        // Dragging and the keyboard move it (pinned apps, #1623).
        property bool movable: false
        property bool lifted: false
        signal moveRequested(int by)
        // A drag, in scene coordinates: started, moved, then let go or cancelled.
        signal dragStarted(point scenePress, point scenePos)
        signal dragMoved(point scenePos)
        signal dragFinished(point scenePos, bool cancelled)
        readonly property bool isOpen: page.openPkgs[page.appKey(app)] === true
        readonly property bool isOff: app.off === true
        // Shown while hidden apps are, to unhide it (#1606).
        readonly property bool isHidden: page.isHidden(app)
        // A clone whose name doesn't tell it from the app (#1513).
        readonly property bool plainClone: (app.profileKind === "clone" || app.cloned === true) && app.named !== true
        readonly property string profileLabel: app.profileKind === "work"
            ? qsTr("%1 (Work)").arg(app.label || "")
            : (plainClone ? qsTr("%1 (Clone)").arg(app.label || "") : (app.label || ""))
        height: grid.cellHeight
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: isHidden
            ? qsTr("%1, hidden").arg(app.label || "")
            : isOff
            ? qsTr("%1, turned off").arg(app.label || "")
            : isOpen
            ? (app.profileKind === "work"
                ? qsTr("%1 (Work), open").arg(app.label || "")
                : (plainClone ? qsTr("%1 (Clone), open").arg(app.label || "") : qsTr("%1, open").arg(app.label || "")))
            : profileLabel
        Accessible.description: !movable ? ""
            : (Qt.platform.os === "osx"
                ? qsTr("Command+Shift+Left or Command+Shift+Right moves it.")
                : qsTr("Ctrl+Shift+Left or Ctrl+Shift+Right moves it."))
        Accessible.onPressAction: page.activate(app)
        Keys.onReturnPressed: page.activate(app)
        Keys.onEnterPressed: page.activate(app)
        Keys.onSpacePressed: page.activate(app)
        Keys.onTabPressed: (event) => {
            event.accepted = place >= 0 && (event.modifiers & (Qt.ControlModifier | Qt.AltModifier)) === 0
                && page.stepFocus(section, place, 1)
        }
        Keys.onBacktabPressed: (event) => {
            event.accepted = place >= 0 && (event.modifiers & (Qt.ControlModifier | Qt.AltModifier)) === 0
                && page.stepFocus(section, place, -1)
        }
        Keys.onPressed: (event) => {
            const shift = (event.modifiers & Qt.ShiftModifier) !== 0
            const ctrl = (event.modifiers & Qt.ControlModifier) !== 0
            if (movable && ctrl && shift && (event.key === Qt.Key_Left || event.key === Qt.Key_Right)) {
                const forward = (event.key === Qt.Key_Right) !== cell.LayoutMirroring.enabled
                cell.moveRequested(forward ? 1 : -1)
                event.accepted = true
            } else if (shift && event.key === Qt.Key_F10) {
                page.showActions(app, true)
                event.accepted = true
            }
        }

        Rectangle {
            anchors.fill: parent
            anchors.margins: 4
            radius: Theme.radiusMd
            color: Theme.surfaceContent
            opacity: tap.pressed || cell.lifted ? 0.12 : (hover.hovered ? 0.06 : 0)
        }
        Rectangle {
            anchors.fill: parent
            anchors.margins: 4
            radius: Theme.radiusMd
            color: "transparent"
            border.width: Theme.focusVisible(cell) ? 2 : 0
            border.color: Theme.primary
        }
        Column {
            anchors.centerIn: parent
            width: parent.width - 12
            spacing: cell.isOff || cell.isHidden ? 6 : 8
            Item {
                anchors.horizontalCenter: parent.horizontalCenter
                width: 48; height: 48
                // A turned-off app is shown faded, as the phone shows it, and a hidden one too.
                opacity: cell.isOff || cell.isHidden ? 0.45 : 1
                AppIcon {
                    anchors.fill: parent
                    base: cell.app.icon || ""
                    sharp: page.hdIcons[page.appKey(cell.app)] || ""
                    name: cell.app.label || ""
                    device: page.iconDevice
                    appKey: page.appKey(cell.app)
                }
                // Cloned / secondary user profile badge (#841). Work profiles already carry Android's briefcase badge.
                Rectangle {
                    visible: cell.app.profileKind === "clone"
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                    anchors.rightMargin: -3
                    anchors.bottomMargin: -2
                    width: 18; height: 18
                    radius: 9
                    color: Theme.primary
                    border.width: 2
                    border.color: Theme.surface
                    Accessible.role: Accessible.StaticText
                    Accessible.name: qsTr("Clone")
                    Icon {
                        anchors.centerIn: parent
                        size: 12
                        name: Icons.copy
                        color: Theme.graphite ? Theme.surface : Theme.primaryContent
                    }
                }
                // Open in a window on this PC.
                Rectangle {
                    visible: cell.isOpen
                    anchors.horizontalCenter: parent.horizontalCenter
                    anchors.top: parent.bottom
                    anchors.topMargin: 3
                    width: 6; height: 6
                    radius: 3
                    color: Theme.primary
                }
            }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                role: "bodySmall"
                text: cell.app.label || ""
                elide: Text.ElideRight
                maximumLineCount: cell.isOff || cell.isHidden ? 1 : 2
                wrapMode: Text.WordWrap
                muted: cell.isOff || cell.isHidden
            }
            Txt {
                objectName: "offTag"
                width: parent.width
                visible: cell.isOff || cell.isHidden
                horizontalAlignment: Text.AlignHCenter
                role: "caption"
                muted: true
                text: cell.isHidden ? qsTr("Hidden") : qsTr("Off")
            }
        }
        HoverHandler { id: hover; cursorShape: cell.lifted ? Qt.ClosedHandCursor : Qt.PointingHandCursor }
        Keys.onMenuPressed: page.showActions(app, true)
        TapHandler {
            id: tap
            // Letting go of a short drag isn't a tap too.
            property bool dragged: false
            onPressedChanged: if (pressed) dragged = false
            onTapped: if (!dragged) page.activate(cell.app)
            onLongPressed: if (!dragged) page.showActions(cell.app)
        }
        TapHandler { acceptedButtons: Qt.RightButton; onTapped: page.showActions(cell.app) }
        DragHandler {
            id: drag
            target: null
            enabled: cell.movable
            acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad | PointerDevice.Stylus
            // Before the grid takes the movement for a scroll.
            dragThreshold: 8
            property point last: Qt.point(0, 0)
            property bool cancelled: false
            onCanceled: cancelled = true
            onActiveChanged: {
                if (active) {
                    cancelled = false
                    tap.dragged = true
                    last = centroid.scenePosition
                    cell.dragStarted(centroid.scenePressPosition, last)
                } else {
                    cell.dragFinished(last, cancelled)
                }
            }
            onCentroidChanged: {
                if (!active)
                    return
                last = centroid.scenePosition
                cell.dragMoved(last)
            }
        }
    }

    // One app of the full list (#762): its icon or initial, its name and
    // package, and a word for its state.
    component AppRow: Item {
        id: row
        property var app: ({})
        readonly property bool faded: app.off === true || app.removed === true
        readonly property string tag: app.removed === true
            ? (app.system === true ? qsTr("Removed") : qsTr("Data kept"))
            : (app.off === true ? qsTr("Off") : (app.system === true ? qsTr("Preinstalled") : ""))
        height: 56
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: tag.length > 0 ? qsTr("%1, %2").arg(app.label || "").arg(tag) : (app.label || "")
        Accessible.description: app.pkg || ""
        Accessible.onPressAction: page.activate(app)
        Keys.onReturnPressed: page.activate(app)
        Keys.onEnterPressed: page.activate(app)
        Keys.onSpacePressed: page.activate(app)
        Keys.onMenuPressed: page.showActions(app)

        Rectangle {
            anchors.fill: parent
            anchors.topMargin: 2
            anchors.bottomMargin: 2
            radius: Theme.radiusMd
            color: Theme.surfaceContent
            opacity: rowTap.pressed ? 0.12 : (rowHover.hovered ? 0.06 : 0)
        }
        Rectangle {
            anchors.fill: parent
            anchors.topMargin: 2
            anchors.bottomMargin: 2
            radius: Theme.radiusMd
            color: "transparent"
            border.width: Theme.focusVisible(row) ? 2 : 0
            border.color: Theme.primary
        }
        AppIcon {
            id: rowIcon
            anchors.left: parent.left
            anchors.leftMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            width: 32; height: 32
            opacity: row.faded ? 0.45 : 1
            sourcePixels: 64
            base: row.app.icon || ""
            sharp: page.hdIcons[page.appKey(row.app)] || ""
            name: row.app.label || ""
            device: page.iconDevice
            appKey: page.appKey(row.app)
        }
        Column {
            anchors.left: rowIcon.right
            anchors.leftMargin: 14
            anchors.right: rowTag.left
            anchors.rightMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            spacing: 2
            Txt {
                width: parent.width
                role: "body"
                text: row.app.label || ""
                elide: Text.ElideRight
                muted: row.faded
            }
            Txt {
                width: parent.width
                role: "caption"
                muted: true
                text: row.app.pkg || ""
                elide: Text.ElideMiddle
            }
        }
        Txt {
            id: rowTag
            objectName: "stateTag"
            anchors.right: parent.right
            anchors.rightMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            visible: text.length > 0
            role: "caption"
            muted: true
            text: row.tag
        }
        HoverHandler { id: rowHover; cursorShape: Qt.PointingHandCursor }
        TapHandler { id: rowTap; onTapped: page.activate(row.app); onLongPressed: page.showActions(row.app) }
        TapHandler { acceptedButtons: Qt.RightButton; onTapped: page.showActions(row.app) }
    }

    Sheet {
        id: appActions
        objectName: "appActions"
        cardWidth: 380
        Column {
            width: parent.width
            spacing: 10

            Txt {
                width: parent.width
                role: "headline"
                text: page.actionApp ? page.actionApp.label : ""
                elide: Text.ElideRight
            }
            Txt {
                width: parent.width
                visible: page.actionOff
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTr("Turned off on %1.").arg(page.deviceName)
            }
            Txt {
                objectName: "removedNote"
                width: parent.width
                visible: page.actionRemoved
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: page.actionSystem
                    ? qsTr("Removed from %1.").arg(page.deviceName)
                    : qsTr("Uninstalled, but its data is still on the phone.")
            }
            Button {
                objectName: "openButton"
                width: parent.width
                visible: page.opens(page.actionApp)
                variant: "tonal"
                iconPath: Icons.window
                text: qsTr("Open in a window")
                onClicked: {
                    appActions.close()
                    page.launch(page.actionApp)
                }
            }
            // Which copy of the app its windows show, kept for the app on this phone.
            ListRow {
                objectName: "continueRow"
                width: parent.width
                visible: page.canContinue && page.opens(page.actionApp)
                title: qsTr("Continue what's open on the phone")
                description: qsTr("The app moves from the phone into the window. Close the window, and it's back on the phone.")
                Toggle {
                    objectName: "continueToggle"
                    checked: page.actionContinues
                    label: qsTr("Continue what's open on the phone")
                    confirmTimeout: 0
                    onToggled: (on) => {
                        page.actionContinues = on
                        Mirror.setContinuesOpen(page.deviceId, page.appKey(page.actionApp), on)
                    }
                }
            }
            Button {
                objectName: "pinButton"
                width: parent.width
                visible: page.canOpen && !page.actionRemoved && !(page.actionInfo && page.actionInfo.noLauncher === true)
                variant: "tonal"
                iconPath: Icons.pin
                text: page.pinsEverywhere
                    ? (page.isPinned(page.actionApp) ? qsTr("Unpin on all phones") : qsTr("Pin on all phones"))
                    : (page.isPinned(page.actionApp) ? qsTr("Unpin") : qsTr("Pin to the top"))
                onClicked: {
                    const app = page.actionApp
                    appActions.close()
                    Preferences.setAppPinned(page.deviceId, page.appKey(app), !page.isPinned(app))
                }
            }
            // Its place among the pinned apps (#1623), one step at a time.
            Row {
                id: moveRow
                objectName: "moveRow"
                width: parent.width
                spacing: 8
                visible: page.actionPinnedAt >= 0 && page.pinned.length > 1
                // In a right-to-left language the first app is on the right.
                readonly property int leftStep: LayoutMirroring.enabled ? 1 : -1
                function canMove(step) {
                    const to = page.actionPinnedAt + step
                    return to >= 0 && to < page.pinned.length
                }
                function move(step) {
                    const from = page.actionPinnedAt
                    const byKeyboard = page.actionByKeyboard
                    appActions.close()
                    page.movePinned(from, from + step, byKeyboard)
                }
                Button {
                    objectName: "moveLeftButton"
                    width: (moveRow.width - moveRow.spacing) / 2
                    enabled: moveRow.canMove(moveRow.leftStep)
                    variant: "tonal"
                    text: qsTr("Move left")
                    onClicked: moveRow.move(moveRow.leftStep)
                }
                Button {
                    objectName: "moveRightButton"
                    width: (moveRow.width - moveRow.spacing) / 2
                    enabled: moveRow.canMove(-moveRow.leftStep)
                    variant: "tonal"
                    text: qsTr("Move right")
                    onClicked: moveRow.move(-moveRow.leftStep)
                }
            }
            // Hidden from this page, kept on the phone (#1606).
            Button {
                objectName: "hideButton"
                width: parent.width
                visible: !!page.actionApp && !page.listingAll
                variant: "tonal"
                iconPath: Icons.eyeOff
                text: page.hidesEverywhere
                    ? (page.isHidden(page.actionApp) ? qsTr("Show on all phones") : qsTr("Hide on all phones"))
                    : (page.isHidden(page.actionApp) ? qsTr("Show on this page") : qsTr("Hide from this page"))
                onClicked: {
                    const app = page.actionApp
                    appActions.close()
                    Preferences.setAppHidden(page.deviceId, page.appKey(app), !page.isHidden(app))
                }
            }
            // A shortcut that opens it straight in a window (#370).
            Button {
                objectName: "shortcutButton"
                width: parent.width
                visible: page.opens(page.actionApp) && Mirror.appShortcutsSupported()
                variant: "tonal"
                iconPath: Icons.pin
                text: page.actionHasShortcut
                    ? (Qt.platform.os === "windows" ? qsTr("Remove from desktop") : qsTr("Remove from app menu"))
                    : (Qt.platform.os === "windows" ? qsTr("Add to desktop") : qsTr("Add to app menu"))
                onClicked: {
                    const k = page.appKey(page.actionApp)
                    appActions.close()
                    if (page.actionHasShortcut)
                        Mirror.removeAppShortcut(page.deviceId, k, page.actionApp.label)
                    else
                        Mirror.addAppShortcut(page.deviceId, k, page.actionApp.label)
                }
            }
            // Looking after the app through Elevated (#762).
            Button {
                objectName: "infoButton"
                width: parent.width
                visible: page.actionManageable && !page.actionRemoved
                variant: "tonal"
                iconPath: Icons.info
                text: qsTr("App info on the phone")
                onClicked: page.manage("info", false)
            }
            Button {
                objectName: "forceStopButton"
                width: parent.width
                visible: page.actionManageable && !page.actionOff && !page.actionRemoved
                variant: "tonal"
                iconPath: Icons.stopSquare
                text: qsTr("Force stop")
                onClicked: page.manage("force_stop", false)
            }
            Button {
                objectName: "turnOnButton"
                width: parent.width
                visible: page.actionManageable && page.actionOff
                variant: "tonal"
                iconPath: Icons.toggleOn
                text: qsTr("Turn on")
                onClicked: page.manage("on", false)
            }
            Button {
                objectName: "clearButton"
                width: parent.width
                visible: page.actionManageable && !page.actionRemoved
                variant: page.confirming === "clear_data" ? "danger" : "outline"
                iconPath: Icons.backspace
                text: page.confirming === "clear_data"
                    ? qsTr("Clear all of %1's data").arg(page.actionApp ? page.actionApp.label : "")
                    : qsTr("Clear storage")
                onClicked: page.manage("clear_data", true)
            }
            Txt {
                width: parent.width
                visible: page.confirming === "clear_data"
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTr("Deletes its accounts, settings and files on the phone. This can't be undone.")
            }
            Button {
                objectName: "turnOffButton"
                width: parent.width
                visible: page.actionManageable && !page.actionOff && !page.actionRemoved
                variant: page.confirming === "off" ? "fill" : "outline"
                iconPath: Icons.toggleOff
                text: page.confirming === "off"
                    ? qsTr("Turn off %1").arg(page.actionApp ? page.actionApp.label : "")
                    : qsTr("Turn off")
                onClicked: page.manage("off", true)
            }
            Txt {
                width: parent.width
                visible: page.confirming === "off"
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTr("It won't run or show up until you turn it on again.")
            }
            // Android's own apps and Google's services: a word before they go (#762).
            Txt {
                objectName: "reliedOnWarning"
                width: parent.width
                visible: (page.confirming === "clear_data" || page.confirming === "off" || page.confirming === "remove")
                    && page.othersRelyOn(page.actionApp)
                role: "bodySmall"
                color: Theme.error
                wrapMode: Text.WordWrap
                text: qsTr("Android and other apps may rely on %1.").arg(page.actionApp ? page.actionApp.label : "")
            }
            // Through Elevated, after a second press confirms it (D349).
            // Secondary profiles (Work/Clone/Twin) must not offer single-user pm uninstall without --user.
            Button {
                objectName: "uninstallButton"
                width: parent.width
                // Not for an app that came with the phone: Android only takes its updates away. Remove is for those.
                visible: page.canUninstall && !!page.actionApp && !(page.actionApp.userId > 0)
                    && !page.actionSystem && !page.actionRemoved
                variant: page.confirming === "uninstall" ? "danger" : "outline"
                iconPath: Icons.trash
                text: page.confirming === "uninstall"
                    ? qsTr("Uninstall it from %1").arg(page.deviceName)
                    : qsTr("Uninstall")
                onClicked: {
                    if (page.confirming !== "uninstall") {
                        page.confirming = "uninstall"
                        return
                    }
                    if (page.canListAll) {
                        page.manage(page.keepData ? "remove_keep_data" : "remove", false)
                        return
                    }
                    appActions.close()
                    Mirror.uninstallApp(page.deviceId, page.actionApp.pkg, page.actionApp.label)
                }
            }
            // Removes an app that came with the phone for its user; Android keeps a copy (#762).
            Button {
                objectName: "removeButton"
                width: parent.width
                visible: page.canListAll && page.actionManageable && page.actionSystem && !page.actionRemoved
                variant: page.confirming === "remove" ? "danger" : "outline"
                iconPath: Icons.trash
                text: page.confirming === "remove"
                    ? qsTr("Remove %1 from %2").arg(page.actionApp ? page.actionApp.label : "").arg(page.deviceName)
                    : qsTr("Remove")
                onClicked: {
                    if (page.confirming !== "remove") {
                        page.confirming = "remove"
                        return
                    }
                    page.manage(page.keepData ? "remove_keep_data" : "remove", false)
                }
            }
            Txt {
                width: parent.width
                visible: page.confirming === "remove"
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTr("You can restore it from System apps.")
            }
            // Uninstalling or removing can leave the app's data on the phone (pm uninstall -k).
            ListRow {
                objectName: "keepDataRow"
                width: parent.width
                visible: page.canListAll && page.actionManageable
                    && (page.confirming === "uninstall" || page.confirming === "remove")
                title: qsTr("Keep its data")
                description: qsTr("Its settings and files stay on the phone.")
                Toggle {
                    objectName: "keepDataToggle"
                    checked: page.keepData
                    label: qsTr("Keep its data")
                    confirmTimeout: 0
                    onToggled: (on) => page.keepData = on
                }
            }
            Button {
                objectName: "restoreButton"
                width: parent.width
                visible: page.canListAll && page.actionManageable && page.actionSystem && page.actionRemoved
                variant: "tonal"
                iconPath: Icons.refresh
                text: qsTr("Restore")
                onClicked: page.manage("restore", false)
            }
        }
    }

    AppGroupSheet {
        id: groupSheet
        objectName: "appGroupSheet"
        page: page
    }

    ContextMenu {
        id: viewMenu
        objectName: "appsViewMenu"
        onChosen: (key) => page.pickView(key)
    }
}
