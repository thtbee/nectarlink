// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Accessible sheet to reorder the navigation rail's page buttons (#1062):
// Move up and Move down buttons for every movable page, with Home pinned first
// and Settings pinned last, plus Reset order. Each movable page also has a
// switch that shows or hides it in the sidebar (#1608); a hidden page keeps
// its place and stays reachable from the Command Palette and links. Each
// change saves immediately.
Sheet {
    id: sheet

    // Optional capability-hidden pages, kept out of the list while preserving
    // their relative positions in the saved order.
    property var hiddenPages: []

    cardWidth: 440

    readonly property var defaultMovable: ["notifications", "messages", "calls", "photos", "apps", "deck", "guide", "adb"]
    readonly property var fullMovable: {
        let saved = []
        try { saved = JSON.parse(Preferences.railPages || "[]") } catch (e) { saved = [] }
        const kept = []
        if (Array.isArray(saved)) {
            for (const raw of saved) {
                const key = String(raw || "").trim().toLowerCase()
                if (defaultMovable.indexOf(key) >= 0 && kept.indexOf(key) < 0)
                    kept.push(key)
            }
        }
        for (const def of defaultMovable) {
            if (kept.indexOf(def) < 0)
                kept.push(def)
        }
        return kept
    }
    readonly property var visibleMovable: {
        const hidden = Array.isArray(hiddenPages) ? hiddenPages : []
        // The adb page is there only while adb commands are on (#1733).
        return fullMovable.filter(k => hidden.indexOf(k) < 0 && (k !== "adb" || AdbCommands.enabled))
    }
    readonly property var shownPages: ["home"].concat(visibleMovable).concat(["settings"])
    readonly property string shownKey: shownPages.join("\n")
    SyncModel { id: listed }
    function syncRows() { listed.sync(shownKey.split("\n").map(key => ({ id: key }))) }
    onShownKeyChanged: syncRows()
    Component.onCompleted: syncRows()
    // The pages the user hid from the sidebar (#1608).
    readonly property var userHidden: {
        let list = []
        try { list = JSON.parse(Preferences.hiddenRailPages || "[]") } catch (e) { list = [] }
        return Array.isArray(list) ? list : []
    }

    function iconFor(key) {
        switch (key) {
        case "home": return Icons.home
        case "notifications": return Icons.bell
        case "messages": return Icons.messages
        case "calls": return Icons.call
        case "photos": return Icons.photo
        case "apps": return Icons.apps
        case "deck": return Icons.deck
        case "guide": return Icons.book
        case "adb": return Icons.terminal
        case "settings": return Icons.settings
        default: return Icons.home
        }
    }

    function labelFor(key) {
        switch (key) {
        case "home": return qsTr("Home")
        case "notifications": return qsTr("Notifications")
        case "messages": return qsTr("Messages")
        case "calls": return qsTr("Calls")
        case "photos": return qsTr("Photos")
        case "apps": return qsTr("Apps")
        case "deck": return qsTr("Deck")
        case "guide": return qsTr("Guide")
        case "adb": return "adb"
        case "settings": return qsTr("Settings")
        default: return ""
        }
    }

    function movePage(key, step) {
        const vis = visibleMovable
        const from = vis.indexOf(key)
        const to = from + step
        if (from < 0 || to < 0 || to >= vis.length)
            return
        const anchorKey = vis[to]
        const rest = fullMovable.filter(k => k !== key)
        const anchorPos = rest.indexOf(anchorKey)
        if (anchorPos < 0)
            return
        const fullTo = step > 0 ? anchorPos + 1 : anchorPos
        Preferences.moveRailPage(key, fullTo)
        const wantUp = step < 0
        Qt.callLater(() => sheet.focusMoveButton(key, wantUp))
    }

    function focusMoveButton(key, preferUp) {
        for (let i = 0; i < pageRepeater.count; ++i) {
            const row = pageRepeater.itemAt(i)
            if (row && row.pageKey === key) {
                const first = preferUp ? row.upBtn : row.downBtn
                const fallback = preferUp ? row.downBtn : row.upBtn
                if (first && first.enabled)
                    first.forceActiveFocus(Qt.TabFocusReason)
                else if (fallback && fallback.enabled)
                    fallback.forceActiveFocus(Qt.TabFocusReason)
                return
            }
        }
    }

    Column {
        width: parent.width
        spacing: 12

        Txt {
            width: parent.width
            role: "headline"
            wrapMode: Text.WordWrap
            text: qsTr("Sidebar pages")
        }
        Txt {
            width: parent.width
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
            text: qsTr("Home stays first and Settings last.")
        }

        Column {
            width: parent.width
            Glides { moves: sheet.opened && !sheet.moving }
            Repeater {
                id: pageRepeater
                model: listed
                delegate: Item {
                    id: pageRow
                    required property string rid
                    required property int index
                    readonly property string modelData: rid
                    readonly property string pageKey: modelData
                    readonly property bool pinned: modelData === "home" || modelData === "settings"
                    readonly property int movableIndex: sheet.visibleMovable.indexOf(modelData)
                    readonly property string pageName: sheet.labelFor(modelData)
                    readonly property bool hiddenByUser: !pinned && sheet.userHidden.indexOf(modelData) >= 0
                    readonly property alias upBtn: upButton
                    readonly property alias downBtn: downButton

                    objectName: "railPageRow_" + modelData
                    width: parent.width
                    height: 44

                    Divider {
                        width: parent.width
                        visible: pageRow.index > 0
                    }

                    Row {
                        anchors.left: parent.left
                        anchors.right: trailing.left
                        anchors.rightMargin: 8
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 12

                        Icon {
                            anchors.verticalCenter: parent.verticalCenter
                            size: Theme.iconMd
                            name: sheet.iconFor(pageRow.modelData)
                            color: pageRow.pinned || pageRow.hiddenByUser ? Theme.surfaceContentVariant : Theme.surfaceContent
                        }
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            width: Math.min(implicitWidth, parent.width - Theme.iconMd - 12)
                            role: "body"
                            elide: Text.ElideRight
                            muted: pageRow.pinned || pageRow.hiddenByUser
                            text: pageRow.pageName
                        }
                    }

                    Item {
                        id: trailing
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        width: pageRow.pinned ? pinnedLabel.implicitWidth : moveButtons.implicitWidth
                        height: parent.height

                        Txt {
                            id: pinnedLabel
                            visible: pageRow.pinned
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            role: "caption"
                            muted: true
                            text: qsTr("Pinned")
                        }
                        Row {
                            id: moveButtons
                            visible: !pageRow.pinned
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 2
                            Toggle {
                                objectName: "railPageShown_" + pageRow.modelData
                                anchors.verticalCenter: parent.verticalCenter
                                compact: true
                                label: qsTr("Show %1 in the sidebar").arg(pageRow.pageName)
                                checked: !pageRow.hiddenByUser
                                onToggled: (on) => Preferences.setRailPageHidden(pageRow.modelData, !on)
                            }
                            Item { width: 6; height: 1 }
                            IconButton {
                                id: upButton
                                objectName: "railPageUp_" + pageRow.modelData
                                iconPath: Icons.arrowUp
                                iconSize: 16
                                enabled: !pageRow.pinned && pageRow.movableIndex > 0
                                label: qsTr("Move %1 up").arg(pageRow.pageName)
                                onClicked: sheet.movePage(pageRow.modelData, -1)
                            }
                            IconButton {
                                id: downButton
                                objectName: "railPageDown_" + pageRow.modelData
                                iconPath: Icons.arrowDown
                                iconSize: 16
                                enabled: !pageRow.pinned && pageRow.movableIndex >= 0
                                    && pageRow.movableIndex < sheet.visibleMovable.length - 1
                                label: qsTr("Move %1 down").arg(pageRow.pageName)
                                onClicked: sheet.movePage(pageRow.modelData, 1)
                            }
                        }
                    }
                }
            }
        }

        Item {
            width: parent.width
            height: Math.max(resetButton.implicitHeight, doneButton.implicitHeight)
            Button {
                id: resetButton
                objectName: "railPagesResetBtn"
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                variant: "text"
                enabled: Preferences.railPagesCustom
                text: qsTr("Reset order")
                onClicked: Preferences.resetRailPages()
            }
            Button {
                id: doneButton
                objectName: "railPagesDoneBtn"
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                text: qsTr("Done")
                onClicked: sheet.close()
            }
        }
    }
}
