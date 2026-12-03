// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// Apps: every app on the phone, to open one in a window of its own on this PC
// (Elevated: the phone runs it on a display of its own). Searchable; Enter
// opens the first match. Apps already open here are marked.
Item {
    id: page
    property bool active: false
    property string deviceId
    property string deviceName

    readonly property var feature: AppController.capsRevision >= 0 && deviceId.length > 0
        ? AppController.featureState(deviceId, "mirroring.app_windows") : ({})
    readonly property bool available: feature.state === "available" || feature.state === "partial"

    readonly property var apps: {
        if (Mirror.appsDevice !== deviceId)
            return []
        try { return JSON.parse(Mirror.apps) } catch (e) { return [] }
    }
    readonly property var recent: {
        if (Mirror.appsDevice !== deviceId)
            return []
        try { return JSON.parse(Mirror.recentApps) } catch (e) { return [] }
    }
    function appKey(app) { return app ? (app.key || app.pkg || "") : "" }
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
    readonly property var pinned: pinnedPkgs.map(key => apps.find(a => page.appKey(a) === key)).filter(a => a !== undefined)
    function isPinned(app) { return app && pinnedPkgs.indexOf(appKey(app)) >= 0 }
    // Chinese names also match their pinyin (search.rs).
    readonly property string query: search.text.trim()
    readonly property var shown: query.length === 0 ? apps
        : apps.filter(a => AppController.textMatches(query, a.pkg, a.label))
    readonly property string loadState: Mirror.appsDevice === deviceId ? Mirror.appsState : ""

    function launch(app) {
        Mirror.startApp(deviceId, appKey(app), app.label)
    }

    // An app's other actions: right-click, the Menu key, or a long press.
    property var actionApp: null
    // Whether that app already has a shortcut: then the menu takes it away (#370).
    property bool actionHasShortcut: false
    property bool confirmUninstall: false
    readonly property var uninstallFeature: AppController.capsRevision >= 0 && deviceId.length > 0
        ? AppController.featureState(deviceId, "mirroring.app_uninstall") : ({})
    readonly property bool canUninstall: uninstallFeature.state === "available"
    function showActions(app) {
        actionApp = app
        actionHasShortcut = Mirror.appShortcutsSupported() && Mirror.hasAppShortcut(deviceId, appKey(app))
        confirmUninstall = false
        appActions.open()
    }

    // Loads the list the first time the page shows for a phone; Refresh reloads it.
    function loadIfNeeded() {
        if (!active || !available || deviceId.length === 0)
            return
        if (Mirror.appsDevice !== deviceId || Mirror.appsState === "" || Mirror.appsState === "failed")
            Mirror.loadApps(deviceId)
    }
    onActiveChanged: if (active) { loadIfNeeded(); search.forceActiveFocus() }
    onDeviceIdChanged: { search.text = ""; loadIfNeeded() }
    onAvailableChanged: loadIfNeeded()
    Component.onCompleted: loadIfNeeded()

    // An app file sent to the phone, which offers to install it (#442).
    FileDialog {
        id: apkPicker
        title: qsTr("Install an app on %1").arg(page.deviceName)
        fileMode: FileDialog.OpenFiles
        nameFilters: [qsTr("Android apps (*.apk)")]
        onAccepted: {
            if (page.deviceId.length > 0 && selectedFiles.length > 0)
                TransferList.send(page.deviceId, selectedFiles.map(url => url.toString()))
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
            width: 40; height: 40
            stroke: 1.5
            path: Icons.apps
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
                : page.feature.reason === "notOnThisDevice"
                    ? qsTr("Opening apps in windows isn't supported on this phone.")
                    : String(page.feature.reason || "").startsWith("android:")
                        ? qsTr("Opening apps in windows needs Android %1 or newer on the phone.").arg(page.feature.reason.slice(8))
                        : (page.feature.reason || qsTr("Set up Wireless debugging in NectarLink on the phone to open its apps here."))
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
                width: parent.width - refresh.width - installApk.width - parent.spacing * 2
                height: parent.height
                radius: Theme.graphite ? Theme.radiusSm : height / 2
                color: Theme.graphite ? "transparent" : Theme.surfaceContainerHighest
                border.width: search.activeFocus ? 2 : (Theme.graphite ? 1 : 0)
                border.color: search.activeFocus ? Theme.primary : Theme.outlineVariant
                Icon {
                    id: searchIcon
                    anchors.left: parent.left
                    anchors.leftMargin: 14
                    anchors.verticalCenter: parent.verticalCenter
                    width: 18; height: 18
                    path: Icons.search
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
                    font.pixelSize: Theme.textPx(14)
                    renderType: Theme.textRenderType
                    color: Theme.surfaceContent
                    selectionColor: Theme.primaryContainer
                    selectedTextColor: Theme.primaryContainerContent
                    clip: true
                    Accessible.name: qsTr("Search apps")
                    Keys.onReturnPressed: if (page.shown.length > 0) page.launch(page.shown[0])
                    Keys.onEnterPressed: if (page.shown.length > 0) page.launch(page.shown[0])
                    Keys.onEscapePressed: text = ""
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: Theme.hintShown(search)
                        role: "body"
                        muted: true
                        text: qsTr("Search %1's apps").arg(page.deviceName)
                    }
                }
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
                onClicked: Mirror.loadApps(page.deviceId)
            }
        }

        // Loading, failed or empty.
        Column {
            anchors.top: toolbar.bottom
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
                text: page.loadState === "failed" ? Mirror.appsError
                    : page.loadState === "ready" ? (page.query.length > 0 ? qsTr("No apps match.") : qsTr("No apps to open."))
                    : qsTr("Getting the phone's apps…")
            }
            Button {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: page.loadState === "failed"
                variant: "tonal"
                size: "sm"
                text: qsTr("Try again")
                onClicked: Mirror.loadApps(page.deviceId)
            }
        }

        ScrollRail { flick: grid }
        GridView {
            id: grid
            anchors.top: toolbar.bottom
            anchors.topMargin: 12
            anchors.bottom: parent.bottom
            width: parent.width
            visible: page.loadState === "ready" && page.shown.length > 0
            clip: true
            model: page.shown
            cellWidth: Math.floor(width / Math.max(1, Math.floor(width / 120)))
            cellHeight: 116
            boundsBehavior: Flickable.StopAtBounds
            reuseItems: true
            cacheBuffer: 400

            header: Column {
                width: grid.width
                visible: page.query.length === 0 && (page.recent.length > 0 || page.pinned.length > 0)
                height: visible ? implicitHeight : 0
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
                Divider { visible: page.pinned.length > 0 && page.recent.length > 0 }
                Txt {
                    visible: page.recent.length > 0
                    role: "label"
                    muted: true
                    text: qsTr("Recent")
                }
                Row {
                    visible: page.recent.length > 0
                    width: parent.width
                    clip: true
                    spacing: 0
                    Repeater {
                        model: page.recent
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
                required property var modelData
                app: modelData
                width: grid.cellWidth
            }
        }
    }

    component AppCell: Item {
        id: cell
        property var app: ({})
        readonly property bool isOpen: page.openPkgs[page.appKey(app)] === true
        readonly property string profileLabel: app.profileKind === "work"
            ? qsTr("%1 (Work)").arg(app.label || "")
            : (app.profileKind === "clone" || app.cloned === true ? qsTr("%1 (Clone)").arg(app.label || "") : (app.label || ""))
        height: grid.cellHeight
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: isOpen
            ? (app.profileKind === "work"
                ? qsTr("%1 (Work), open").arg(app.label || "")
                : (app.profileKind === "clone" || app.cloned === true ? qsTr("%1 (Clone), open").arg(app.label || "") : qsTr("%1, open").arg(app.label || "")))
            : profileLabel
        Accessible.onPressAction: page.launch(app)
        Keys.onReturnPressed: page.launch(app)
        Keys.onEnterPressed: page.launch(app)
        Keys.onSpacePressed: page.launch(app)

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
            spacing: 8
            Item {
                anchors.horizontalCenter: parent.horizontalCenter
                width: 48; height: 48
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
                        width: 10; height: 10
                        path: Icons.copy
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
                maximumLineCount: 2
                wrapMode: Text.WordWrap
            }
        }
        HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
        Keys.onMenuPressed: page.showActions(app)
        TapHandler { id: tap; onTapped: page.launch(cell.app); onLongPressed: page.showActions(cell.app) }
        TapHandler { acceptedButtons: Qt.RightButton; onTapped: page.showActions(cell.app) }
    }

    Sheet {
        id: appActions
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
            Button {
                width: parent.width
                variant: "tonal"
                iconPath: Icons.window
                text: qsTr("Open in a window")
                onClicked: {
                    appActions.close()
                    page.launch(page.actionApp)
                }
            }
            Button {
                width: parent.width
                variant: "tonal"
                iconPath: Icons.pin
                text: page.isPinned(page.actionApp) ? qsTr("Unpin") : qsTr("Pin to the top")
                onClicked: {
                    const app = page.actionApp
                    appActions.close()
                    Preferences.setAppPinned(page.deviceId, page.appKey(app), !page.isPinned(app))
                }
            }
            // A shortcut that opens it straight in a window (#370).
            Button {
                width: parent.width
                visible: Mirror.appShortcutsSupported()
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
            // Through Elevated, after a second press confirms it (D349).
            // Secondary profiles (Work/Clone/Twin) must not offer single-user pm uninstall without --user.
            Button {
                width: parent.width
                visible: page.canUninstall && !!page.actionApp && !(page.actionApp.userId > 0)
                variant: page.confirmUninstall ? "fill" : "outline"
                iconPath: Icons.trash
                text: page.confirmUninstall
                    ? qsTr("Uninstall it from %1").arg(page.deviceName)
                    : qsTr("Uninstall")
                onClicked: {
                    if (!page.confirmUninstall) {
                        page.confirmUninstall = true
                        return
                    }
                    appActions.close()
                    Mirror.uninstallApp(page.deviceId, page.actionApp.pkg, page.actionApp.label)
                }
            }
        }
    }
}
