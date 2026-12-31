// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// Editor for apps kept out of clipboard history and clipboard sync (#1279).
// Shows the current list (name, icon where available, Remove) and an Add view
// listing currently running windowed apps plus a browse-for-.exe fallback.
Sheet {
    id: sheet
    cardWidth: 560

    property bool picking: false
    property var runningApps: []
    property bool scanning: false

    readonly property var excludedApps: {
        try { return JSON.parse(Preferences.clipboardExcludedApps || "[]") } catch (e) { return [] }
    }
    readonly property var availableRunningApps: {
        const taken = {}
        for (let i = 0; i < excludedApps.length; i++)
            taken[String(excludedApps[i].exe || "").toLowerCase()] = true
        return runningApps.filter((a) => !taken[String(a.exe || "").toLowerCase()])
    }

    function refreshRunning() {
        if (scanning) return
        scanning = true
        Preferences.runningClipboardApps()
    }

    Connections {
        target: Preferences
        function onRunningClipboardAppsReady(apps) {
            sheet.scanning = false
            try {
                const list = JSON.parse(apps || "[]")
                sheet.runningApps = Array.isArray(list) ? list : []
            } catch (e) {
                sheet.runningApps = []
            }
        }
    }

    function show() {
        picking = false
        refreshRunning()
        open()
    }

    function openPicker() {
        refreshRunning()
        picking = true
    }

    function addApp(app) {
        const value = String(app || "").trim()
        if (value.length === 0)
            return
        Preferences.addClipboardExcludedApp(value)
        picking = false
    }

    function removeApp(exe) {
        Preferences.removeClipboardExcludedApp(String(exe || ""))
    }

    function setAppMode(exe, mode) {
        Preferences.setClipboardExcludedAppMode(String(exe || ""), String(mode || "excluded"))
    }

    onOpenedChanged: {
        if (!opened)
            picking = false
    }

    FilePicker {
        id: exePicker
        what: "choose_app"
        title: qsTr("Choose an app")
        fileMode: FileDialog.OpenFile
        nameFilters: [qsTr("Programs (*.exe)")]
        onAccepted: sheet.addApp(selectedFile.toString())
    }

    // The other view comes from its side.
    Glide { id: turn; item: views }
    onPickingChanged: {
        const way = Qt.application.layoutDirection === Qt.RightToLeft ? -1 : 1
        if (opened && entrance === 1)
            turn.come((picking ? way : -way) * Theme.pageTravel, 0)
    }

    // Single wrapper so Sheet's body.childrenRect.height follows the active view.
    Item {
        id: views
        width: parent.width
        height: sheet.picking ? pickerView.implicitHeight : listView.implicitHeight

    // ---- List view: currently excluded apps ----
    Column {
        id: listView
        visible: !sheet.picking
        width: parent.width
        spacing: 12

        Txt {
            width: parent.width
            text: qsTr("Apps kept out of clipboard history")
            role: "headline"
            wrapMode: Text.WordWrap
        }

        Txt {
            width: parent.width
            text: qsTr("Excluded: not saved and not sent to your other devices. History only: not saved on either device, but the latest copy still syncs.")
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
        }

        Item {
            width: parent.width
            height: excludedList.height
            visible: sheet.excludedApps.length > 0

            ListView {
                id: excludedList
                objectName: "excludedAppsList"
                width: parent.width
                height: Math.min(280, Math.max(48, contentHeight))
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                spacing: 4
                model: SyncModel { rows: sheet.excludedApps.map(a => Object.assign({ id: a.exe }, a)) }
                // Not for what changed while the sheet was closed.
                remove: RowLeaves { on: sheet.entrance === 1 }
                Accessible.role: Accessible.List
                Accessible.name: qsTr("Apps kept out of clipboard history")

                delegate: Rectangle {
                    id: entryRow
                    required property string json
                    readonly property var modelData: JSON.parse(json)
                    readonly property Glide glide: Glide { item: entryRow }
                    ListView.onAdd: if (sheet.entrance === 1) glide.come(0, Theme.rowTravel)
                    required property int index
                    readonly property string exeName: String(modelData.exe || "")
                    readonly property string displayName: String(modelData.name || "").length > 0 ? String(modelData.name) : exeName
                    readonly property string iconSource: String(modelData.icon || "")
                    readonly property string mode: String(modelData.mode || "") === "history_only" ? "history_only" : "excluded"
                    readonly property bool showExe: displayName.toLowerCase() !== exeName.toLowerCase()

                    width: ListView.view.width
                    height: Math.max(48, modeToggle.implicitHeight + 12)
                    radius: Theme.radiusMd
                    color: entryHover.hovered ? Theme.surfaceContainerHigh : "transparent"
                    Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }

                    Item {
                        id: entryIcon
                        anchors.left: parent.left
                        anchors.leftMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        width: 24
                        height: 24
                        Image {
                            id: entryIconImage
                            objectName: "excludedAppIconImage:" + entryRow.exeName
                            anchors.centerIn: parent
                            width: 20
                            height: 20
                            visible: entryRow.iconSource.length > 0 && status === Image.Ready
                            source: entryRow.iconSource
                            asynchronous: true
                            fillMode: Image.PreserveAspectFit
                            smooth: true
                            mipmap: true
                            sourceSize.width: 40
                            sourceSize.height: 40
                        }
                        Icon {
                            objectName: "excludedAppIconPlaceholder:" + entryRow.exeName
                            anchors.centerIn: parent
                            visible: !(entryRow.iconSource.length > 0 && entryIconImage.status === Image.Ready)
                            size: Theme.iconMd
                            name: Icons.window
                            color: Theme.surfaceContentVariant
                        }
                    }

                    Column {
                        anchors.left: entryIcon.right
                        anchors.leftMargin: 10
                        anchors.right: modeToggle.left
                        anchors.rightMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 1
                        Txt {
                            width: parent.width
                            text: entryRow.displayName
                            role: "body"
                            maximumLineCount: 1
                            elide: Text.ElideRight
                        }
                        Txt {
                            visible: entryRow.showExe
                            width: parent.width
                            text: entryRow.exeName
                            role: "caption"
                            muted: true
                            maximumLineCount: 1
                            elide: Text.ElideRight
                        }
                    }

                    Segmented {
                        id: modeToggle
                        objectName: "excludedAppMode:" + entryRow.exeName
                        anchors.right: removeButton.left
                        anchors.rightMargin: 6
                        anchors.verticalCenter: parent.verticalCenter
                        value: entryRow.mode
                        options: [
                            { value: "excluded", label: qsTr("Excluded") },
                            { value: "history_only", label: qsTr("History only") }
                        ]
                        Accessible.name: qsTr("Rule for %1").arg(entryRow.displayName)
                        onPicked: (next) => sheet.setAppMode(entryRow.exeName, next)
                    }

                    Button {
                        id: removeButton
                        objectName: "removeExcludedApp:" + entryRow.exeName
                        anchors.right: parent.right
                        anchors.rightMargin: 6
                        anchors.verticalCenter: parent.verticalCenter
                        variant: "text"
                        size: "sm"
                        text: qsTr("Remove")
                        Accessible.name: qsTr("Remove %1").arg(entryRow.displayName)
                        onClicked: sheet.removeApp(entryRow.exeName)
                    }

                    HoverHandler { id: entryHover }
                }
            }
            ScrollRail { flick: excludedList; inset: 2 }
        }

        Txt {
            objectName: "excludedAppsEmptyText"
            visible: sheet.excludedApps.length === 0
            width: parent.width
            role: "body"
            muted: true
            wrapMode: Text.WordWrap
            text: qsTr("None yet. Password managers that mark copies private are already skipped.")
        }

        Row {
            anchors.right: parent.right
            spacing: 10
            Button {
                objectName: "addExcludedAppButton"
                variant: "tonal"
                iconPath: Icons.plus
                text: qsTr("Add")
                onClicked: sheet.openPicker()
            }
            Button {
                variant: "text"
                text: qsTr("Close")
                onClicked: sheet.close()
            }
        }
    }

    // ---- Add view: running windowed apps + browse for .exe ----
    Column {
        id: pickerView
        visible: sheet.picking
        width: parent.width
        spacing: 12

        Txt {
            width: parent.width
            text: qsTr("Add an app")
            role: "headline"
            wrapMode: Text.WordWrap
        }

        Txt {
            width: parent.width
            text: qsTr("Pick a running app, or browse for its program file (.exe).")
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
        }

        Item {
            width: parent.width
            height: runningList.height
            visible: sheet.availableRunningApps.length > 0

            ListView {
                id: runningList
                objectName: "runningAppsList"
                width: parent.width
                height: Math.min(260, Math.max(48, contentHeight))
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                spacing: 4
                model: sheet.availableRunningApps
                Accessible.role: Accessible.List
                Accessible.name: qsTr("Running apps")

                delegate: Rectangle {
                    id: pickRow
                    required property var modelData
                    required property int index
                    readonly property string exeName: String(modelData.exe || "")
                    readonly property string displayName: String(modelData.name || "").length > 0 ? String(modelData.name) : exeName
                    readonly property string iconSource: String(modelData.icon || "")
                    readonly property bool showExe: displayName.toLowerCase() !== exeName.toLowerCase()

                    objectName: "pickRunningApp:" + exeName
                    width: ListView.view.width
                    height: 44
                    radius: Theme.radiusMd
                    activeFocusOnTab: true
                    color: pickHover.hovered ? Theme.surfaceContainerHigh : "transparent"
                    Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }
                    border.width: Theme.focusVisible(pickRow) ? 2 : 0
                    border.color: Theme.primary

                    Accessible.role: Accessible.ListItem
                    Accessible.name: displayName
                    Accessible.onPressAction: sheet.addApp(pickRow.exeName)
                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                            sheet.addApp(pickRow.exeName)
                            event.accepted = true
                        }
                    }

                    Item {
                        id: pickIcon
                        anchors.left: parent.left
                        anchors.leftMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        width: 24
                        height: 24
                        Image {
                            id: pickIconImage
                            objectName: "pickAppIconImage:" + pickRow.exeName
                            anchors.centerIn: parent
                            width: 20
                            height: 20
                            visible: pickRow.iconSource.length > 0 && status === Image.Ready
                            source: pickRow.iconSource
                            asynchronous: true
                            fillMode: Image.PreserveAspectFit
                            smooth: true
                            mipmap: true
                            sourceSize.width: 40
                            sourceSize.height: 40
                        }
                        Icon {
                            objectName: "pickAppIconPlaceholder:" + pickRow.exeName
                            anchors.centerIn: parent
                            visible: !(pickRow.iconSource.length > 0 && pickIconImage.status === Image.Ready)
                            size: Theme.iconMd
                            name: Icons.window
                            color: Theme.surfaceContentVariant
                        }
                    }

                    Column {
                        anchors.left: pickIcon.right
                        anchors.leftMargin: 10
                        anchors.right: parent.right
                        anchors.rightMargin: 12
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 1
                        Txt {
                            width: parent.width
                            text: pickRow.displayName
                            role: "body"
                            maximumLineCount: 1
                            elide: Text.ElideRight
                        }
                        Txt {
                            visible: pickRow.showExe
                            width: parent.width
                            text: pickRow.exeName
                            role: "caption"
                            muted: true
                            maximumLineCount: 1
                            elide: Text.ElideRight
                        }
                    }

                    HoverHandler { id: pickHover; cursorShape: Theme.controlCursor }
                    TapHandler { onTapped: sheet.addApp(pickRow.exeName) }
                }
            }
            ScrollRail { flick: runningList; inset: 2 }
        }

        Txt {
            objectName: "runningAppsEmptyText"
            visible: !sheet.scanning && sheet.availableRunningApps.length === 0
            width: parent.width
            role: "body"
            muted: true
            wrapMode: Text.WordWrap
            text: qsTr("No other apps with a window are running.")
        }

        Row {
            anchors.right: parent.right
            spacing: 10
            Button {
                objectName: "browseExcludedExeButton"
                variant: "tonal"
                iconPath: Icons.folder
                text: qsTr("Browse for .exe…")
                onClicked: exePicker.open()
            }
            Button {
                objectName: "backToExcludedListButton"
                variant: "text"
                text: qsTr("Back")
                onClicked: sheet.picking = false
            }
        }
    }
    }
}
