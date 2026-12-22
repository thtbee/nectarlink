// SPDX-License-Identifier: GPL-3.0-or-later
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
// turned-off apps left out, both for each phone (#1606).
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
    // Apps pinned to the top (#477), in the order they were pinned.
    readonly property var pinnedPkgs: {
        Preferences.pinsRevision
        try { return JSON.parse(Preferences.pinnedApps(deviceId)) } catch (e) { return [] }
    }
    readonly property var pinned: pinnedPkgs.map(key => apps.find(a => page.appKey(a) === key))
        .filter(a => a !== undefined && page.kept(a))
    function isPinned(app) { return app && pinnedPkgs.indexOf(appKey(app)) >= 0 }
    // Apps hidden from the page (#1606), kept for each phone.
    readonly property var hiddenKeys: {
        Preferences.pinsRevision
        try { return JSON.parse(Preferences.hiddenApps(deviceId)) } catch (e) { return [] }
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
    readonly property var shown: query.length === 0 ? listed
        : listed.filter(a => AppController.textMatches(query, a.pkg, a.label))
    SyncModel { id: gridApps }
    SyncModel { id: systemApps }
    function syncApps() {
        const rows = shown.map(a => Object.assign({ id: appKey(a) }, a))
        gridApps.sync(listingAll ? [] : rows)
        systemApps.sync(listingAll ? rows : [])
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
    // Why apps don't open in windows now, in a line (#528).
    readonly property string whyNoWindows: {
        const f = feature || {}
        if (f.reason === "notOnThisDevice")
            return qsTr("Opening apps in windows isn't supported on this phone.")
        if (String(f.reason || "").startsWith("android:"))
            return qsTr("Opening apps in windows needs Android %1 or newer on the phone.").arg(f.reason.slice(8))
        // Over a cable, Elevated starts only with adb on this PC (#1250).
        if (f.action === "raisePower" && f.target === "elevated")
            return qsTr("Opening apps in windows needs Elevated running on the phone. Set it up in NectarLink on the phone, or plug the phone into this PC with USB debugging on. A cable also needs adb on this PC: Settings › Install on a phone gets it.")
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
    // The action waiting for its second press: "uninstall", "remove", "clear_data" or "off".
    property string confirming: ""
    // Uninstalling or removing the app in the sheet keeps its data on the phone (#762).
    property bool keepData: false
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
    function showActions(app) {
        actionApp = app
        actionHasShortcut = canOpen && Mirror.appShortcutsSupported() && Mirror.hasAppShortcut(deviceId, appKey(app))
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
    onDeviceIdChanged: { search.text = ""; showAll = false; showHidden = false; loadIfNeeded() }
    onHiddenCountChanged: if (hiddenCount === 0) showHidden = false
    // The full list loads when System apps turns on, and again on Refresh.
    onListingAllChanged: if (listingAll && active) Mirror.loadAllApps(deviceId)
    onAvailableChanged: loadIfNeeded()
    Component.onCompleted: {
        syncApps()
        loadIfNeeded()
    }

    // The More menu's entries (#1606).
    function viewEntries() {
        return [
            { key: "off", label: qsTr("Show turned-off apps"), icon: Icons.toggleOff, checked: !hideOff },
            { key: "hidden", label: hiddenCount > 0 ? qsTr("Show hidden apps (%1)").arg(hiddenCount) : qsTr("Show hidden apps"),
              icon: Icons.eyeOff, checked: showHidden, enabled: hiddenCount > 0 }
        ]
    }
    function pickView(key) {
        if (key === "off")
            Preferences.setHideOffApps(deviceId, !hideOff)
        else if (key === "hidden")
            showHidden = !showHidden
    }

    // An app file sent to the phone, which offers to install it (#442).
    FileDialog {
        id: apkPicker
        title: qsTr("Install an app on %1").arg(page.deviceName)
        fileMode: FileDialog.OpenFiles
        nameFilters: [qsTr("Android apps (*.apk)")]
        onAccepted: {
            if (page.deviceId.length > 0 && selectedFiles.length > 0)
                Mirror.installApks(page.deviceId, page.urlStrings(selectedFiles))
        }
    }

    // ---- No phone, or opening apps isn't available yet ----
    Column {
        anchors.centerIn: parent
        width: Math.min(parent.width - Theme.contentPadding * 2, 420)
        spacing: 12
        visible: page.deviceId.length === 0 || !page.available
        Icon {
            anchors.horizontalCenter: parent.horizontalCenter
            size: 40
            name: Icons.apps
            stroke: 1.5
            color: Theme.surfaceContentVariant
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            role: "title"
            text: page.deviceId.length === 0 ? qsTr("Phone apps")
                : qsTr("Open %1's apps here").arg(page.deviceName)
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WordWrap
            role: "body"
            muted: true
            text: page.deviceId.length === 0
                ? qsTr("Pair your phone to open its apps in windows on this PC.")
                : page.whyNoWindows
        }
        LockChip {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: page.deviceId.length > 0 && label.length > 0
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
        anchors.topMargin: 8

        Row {
            id: toolbar
            width: parent.width
            height: 40
            spacing: 8

            Rectangle {
                width: parent.width - refresh.width - installApk.width - viewMenuButton.width - parent.spacing * 3
                    - (allChip.visible ? allChip.width + parent.spacing : 0)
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
                TextInput {
                    id: search
                    anchors.left: searchIcon.right
                    anchors.leftMargin: 10
                    anchors.right: parent.right
                    anchors.rightMargin: 14
                    anchors.verticalCenter: parent.verticalCenter
                    font.family: Theme.fontUi
                    font.variableAxes: Theme.fieldAxes
                    font.pixelSize: Theme.textPx(14)
                    renderType: Theme.textRenderType
                    color: Theme.surfaceContent
                    selectionColor: Theme.primaryContainer
                    selectedTextColor: Theme.primaryContainerContent
                    clip: true
                    Accessible.name: qsTr("Search apps")
                    Keys.onReturnPressed: if (page.shown.length > 0) page.activate(page.shown[0])
                    Keys.onEnterPressed: if (page.shown.length > 0) page.activate(page.shown[0])
                    Keys.onEscapePressed: text = ""
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width
                        visible: Theme.hintShown(search)
                        role: "body"
                        muted: true
                        text: qsTr("Search %1's apps").arg(page.deviceName)
                    }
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
                description: qsTr("Lists every app on %1, preinstalled ones too").arg(page.deviceName)
                Accessible.checkable: true
                Accessible.checked: page.showAll
                onClicked: page.showAll = !page.showAll
            }
            IconButton {
                id: installApk
                anchors.verticalCenter: parent.verticalCenter
                iconPath: Icons.download
                label: qsTr("Install an app (.apk) on %1").arg(page.deviceName)
                onClicked: apkPicker.open()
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
                    wrapMode: Text.WordWrap
                    role: "body"
                    text: page.whyNoWindows + " "
                        + qsTr("Right-click an app, or press and hold it, for what you can do with it.")
                }
                LockChip {
                    id: noteChip
                    anchors.verticalCenter: parent.verticalCenter
                    visible: label.length > 0
                    feature: page.feature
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
                // What the rows show, not whether they're seen: the page or the
                // grid being hidden mustn't fold them away (#1627).
                readonly property bool shown: page.query.length === 0
                    && (page.recentShown.length > 0 || page.pinned.length > 0)
                width: grid.width
                visible: shown
                height: shown ? implicitHeight : 0
                spacing: 8
                bottomPadding: 8

                Txt {
                    visible: page.pinned.length > 0
                    role: "label"
                    muted: true
                    text: qsTr("Pinned")
                }
                Flow {
                    visible: page.pinned.length > 0
                    width: parent.width
                    Repeater {
                        model: page.pinned
                        delegate: AppCell {
                            required property var modelData
                            app: modelData
                            width: grid.cellWidth
                        }
                    }
                }
                Divider { visible: page.pinned.length > 0 && page.recentShown.length > 0 }
                Txt {
                    visible: page.recentShown.length > 0
                    role: "label"
                    muted: true
                    text: qsTr("Recent")
                }
                Row {
                    visible: page.recentShown.length > 0
                    width: parent.width
                    clip: true
                    spacing: 0
                    Repeater {
                        model: page.recentShown
                        delegate: AppCell {
                            required property var modelData
                            app: modelData
                            width: grid.cellWidth
                        }
                    }
                }
                Divider {}
                Txt {
                    topPadding: 4
                    role: "label"
                    muted: true
                    text: qsTr("All apps")
                }
            }

            delegate: AppCell {
                required property string json
                app: JSON.parse(json)
                width: grid.cellWidth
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
            delegate: AppRow {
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

    component AppCell: Item {
        id: cell
        property var app: ({})
        readonly property bool isOpen: page.openPkgs[page.appKey(app)] === true
        readonly property bool isOff: app.off === true
        // Shown while hidden apps are, to unhide it (#1606).
        readonly property bool isHidden: page.isHidden(app)
        readonly property string profileLabel: app.profileKind === "work"
            ? qsTr("%1 (Work)").arg(app.label || "")
            : (app.profileKind === "clone" || app.cloned === true ? qsTr("%1 (Clone)").arg(app.label || "") : (app.label || ""))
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
                : (app.profileKind === "clone" || app.cloned === true ? qsTr("%1 (Clone), open").arg(app.label || "") : qsTr("%1, open").arg(app.label || "")))
            : profileLabel
        Accessible.onPressAction: page.activate(app)
        Keys.onReturnPressed: page.activate(app)
        Keys.onEnterPressed: page.activate(app)
        Keys.onSpacePressed: page.activate(app)

        Rectangle {
            anchors.fill: parent
            anchors.margins: 4
            radius: Theme.radiusMd
            color: Theme.surfaceContent
            opacity: tap.pressed ? 0.12 : (hover.hovered ? 0.06 : 0)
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
                Image {
                    id: icon
                    anchors.fill: parent
                    source: cell.app.icon || ""
                    sourceSize: Qt.size(96, 96)
                    asynchronous: true
                    smooth: true
                    mipmap: true
                    visible: status === Image.Ready
                }
                Avatar {
                    anchors.fill: parent
                    visible: icon.status !== Image.Ready
                    name: cell.app.label || ""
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
        HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
        Keys.onMenuPressed: page.showActions(app)
        TapHandler { id: tap; onTapped: page.activate(cell.app); onLongPressed: page.showActions(cell.app) }
        TapHandler { acceptedButtons: Qt.RightButton; onTapped: page.showActions(cell.app) }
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
        Item {
            id: rowIcon
            anchors.left: parent.left
            anchors.leftMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            width: 32; height: 32
            opacity: row.faded ? 0.45 : 1
            Image {
                id: rowImage
                anchors.fill: parent
                source: row.app.icon || ""
                sourceSize: Qt.size(64, 64)
                asynchronous: true
                smooth: true
                mipmap: true
                visible: status === Image.Ready
            }
            Avatar {
                anchors.fill: parent
                visible: rowImage.status !== Image.Ready
                name: row.app.label || ""
            }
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
                text: qsTr("Turned off on %1. Turn it on to open it.").arg(page.deviceName)
            }
            Txt {
                objectName: "removedNote"
                width: parent.width
                visible: page.actionRemoved
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: page.actionSystem
                    ? qsTr("Removed from %1. Restore it to use it again.").arg(page.deviceName)
                    : qsTr("Uninstalled with its data kept. Install it again to get it back as it was.")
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
            Button {
                objectName: "pinButton"
                width: parent.width
                visible: page.canOpen && !page.actionRemoved && !(page.actionInfo && page.actionInfo.noLauncher === true)
                variant: "tonal"
                iconPath: Icons.pin
                text: page.isPinned(page.actionApp) ? qsTr("Unpin") : qsTr("Pin to the top")
                onClicked: {
                    const app = page.actionApp
                    appActions.close()
                    Preferences.setAppPinned(page.deviceId, page.appKey(app), !page.isPinned(app))
                }
            }
            // Hidden from this page, kept on the phone (#1606).
            Button {
                objectName: "hideButton"
                width: parent.width
                visible: !!page.actionApp && !page.listingAll
                variant: "tonal"
                iconPath: Icons.eyeOff
                text: page.isHidden(page.actionApp) ? qsTr("Show on this page") : qsTr("Hide from this page")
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
                variant: page.confirming === "clear_data" ? "fill" : "outline"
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
                text: qsTr("Its accounts, settings and files on the phone go. This can't be undone.")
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
                text: qsTr("It stays on the phone but won't run or show up until you turn it on again.")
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
                variant: page.confirming === "uninstall" ? "fill" : "outline"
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
                variant: page.confirming === "remove" ? "fill" : "outline"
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
                text: qsTr("Android keeps a copy, so you can restore it from System apps.")
            }
            // Uninstalling or removing can leave the app's data on the phone (pm uninstall -k).
            ListRow {
                objectName: "keepDataRow"
                width: parent.width
                visible: page.canListAll && page.actionManageable
                    && (page.confirming === "uninstall" || page.confirming === "remove")
                title: qsTr("Keep its data")
                description: qsTr("Its settings and files stay on the phone, for when it comes back.")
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

    ContextMenu {
        id: viewMenu
        objectName: "appsViewMenu"
        onChosen: (key) => page.pickView(key)
    }
}
