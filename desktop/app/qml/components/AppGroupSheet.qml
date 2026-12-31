// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Makes or changes a group of the phone's apps that open together (#1085): its
// name, and its apps in the order they open, numbered as they're picked.
Sheet {
    id: sheet
    // The Apps page: its phone, its apps and their icons.
    required property Item page
    // As many windows as a phone opens for one PC.
    readonly property int most: 10

    property string groupId: ""
    // The phone it's for: the page can turn to another one meanwhile.
    property string deviceId: ""
    property string name: ""
    // App keys, in order.
    property var chosen: []
    property bool confirmDelete: false
    readonly property bool complete: name.trim().length > 0 && chosen.length > 0

    cardWidth: 460
    onOpenedChanged: confirmDelete = false

    // `group` as in Preferences.appGroups, or null for a new one.
    function openFor(group) {
        groupId = group ? group.id : ""
        deviceId = page.deviceId
        name = group ? group.name : ""
        nameField.text = name
        chosen = group ? group.apps.slice() : []
        search.text = ""
        open()
        nameField.forceActiveFocus()
    }
    function toggle(key) {
        if (chosen.indexOf(key) >= 0)
            chosen = chosen.filter((k) => k !== key)
        else if (chosen.length < most)
            chosen = chosen.concat([key])
    }
    function save() {
        if (complete && Preferences.saveAppGroup(groupId, deviceId, name.trim(), JSON.stringify(chosen)).length > 0)
            close()
    }

    // Every app that opens, after any in the group that the phone hasn't now.
    readonly property var apps: {
        if (!sheet.seen)
            return []
        const here = page.apps.filter((a) => a.off !== true)
        const gone = chosen.filter((key) => !here.some((a) => page.appKey(a) === key))
            .map((key) => ({ key: key, pkg: key.split("@")[0], label: key.split("@")[0], icon: "" }))
        return gone.concat(here)
    }
    readonly property string query: search.text.trim()
    readonly property var shown: query.length === 0 ? apps
        : apps.filter((a) => AppController.textMatches(query, a.pkg, a.label))

    Column {
        width: parent.width
        spacing: 12

        Txt {
            width: parent.width
            role: "headline"
            text: sheet.groupId.length === 0 ? qsTr("New app group") : qsTr("Edit app group")
        }
        Txt {
            width: parent.width
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
            text: qsTr("One click opens these apps, each in a window of its own. A Deck tile can open them too.")
        }

        component Box: Rectangle {
            property Item field
            width: parent.width
            height: 40
            radius: Theme.radiusSm
            color: Theme.graphite ? "transparent" : Theme.surfaceContainerHighest
            border.width: field && field.activeFocus ? 2 : (Theme.graphite ? 1 : 0)
            border.color: field && field.activeFocus ? Theme.primary : Theme.outlineVariant
        }
        Box {
            field: nameField
            Field {
                id: nameField
                objectName: "groupName"
                anchors.fill: parent
                anchors.leftMargin: 14
                anchors.rightMargin: 14
                verticalAlignment: TextInput.AlignVCenter
                maximumLength: 40
                hint: qsTranslate("AdbPage", "Name")
                Accessible.name: qsTranslate("AdbPage", "Name")
                onTextEdited: sheet.name = text
                Keys.onReturnPressed: sheet.save()
                Keys.onEnterPressed: sheet.save()
            }
        }
        Box {
            field: search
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
                objectName: "groupSearch"
                anchors.left: searchIcon.right
                anchors.leftMargin: 10
                anchors.right: parent.right
                anchors.rightMargin: 14
                anchors.verticalCenter: parent.verticalCenter
                Accessible.name: qsTranslate("AppsSheet", "Search apps")
                hint: qsTranslate("AppsSheet", "Search apps")
            }
        }
        Txt {
            objectName: "groupCount"
            width: parent.width
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
            text: sheet.chosen.length >= sheet.most
                ? qsTr("%1 of %1 apps: a phone opens no more at once.").arg(sheet.most)
                : qsTr("%1 of %2 apps, opened in this order").arg(sheet.chosen.length).arg(sheet.most)
        }

        Item {
            width: parent.width
            height: Math.max(140, Math.min(300, sheet.height - 420))
            Txt {
                anchors.centerIn: parent
                visible: sheet.shown.length === 0
                role: "body"
                muted: true
                text: qsTranslate("AppsSheet", "No apps match.")
            }
            ScrollRail { flick: list }
            ListView {
                id: list
                objectName: "groupApps"
                anchors.fill: parent
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                model: sheet.shown
                Accessible.role: Accessible.List
                delegate: Item {
                    id: row
                    required property var modelData
                    required property int index
                    readonly property string key: sheet.page.appKey(modelData)
                    readonly property int place: sheet.chosen.indexOf(key)
                    readonly property bool blocked: place < 0 && sheet.chosen.length >= sheet.most
                    readonly property string label: modelData.profileKind === "work"
                        ? qsTranslate("AppsPage", "%1 (Work)").arg(modelData.label)
                        : ((modelData.profileKind === "clone" || modelData.cloned === true) && modelData.named !== true
                            ? qsTranslate("AppsPage", "%1 (Clone)").arg(modelData.label) : modelData.label)
                    objectName: "groupApp_" + key
                    width: list.width
                    height: 44
                    opacity: blocked ? 0.5 : 1
                    activeFocusOnTab: true
                    onActiveFocusChanged: if (activeFocus) list.positionViewAtIndex(index, ListView.Contain)
                    Accessible.role: Accessible.CheckBox
                    Accessible.name: label
                    Accessible.checked: place >= 0
                    Accessible.onPressAction: sheet.toggle(key)
                    Accessible.onToggleAction: sheet.toggle(key)
                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Space || event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                            sheet.toggle(row.key)
                            event.accepted = true
                        }
                    }
                    Rectangle {
                        anchors.fill: parent
                        anchors.margins: 1
                        radius: Theme.radiusSm
                        color: Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b,
                                       rowTap.pressed ? 0.12 : rowHover.hovered ? 0.06 : 0)
                        border.width: Theme.focusVisible(row) ? 2 : 0
                        border.color: Theme.primary
                    }
                    AppIcon {
                        id: rowIcon
                        anchors.left: parent.left
                        anchors.leftMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        width: 28; height: 28
                        sourcePixels: 56
                        base: row.modelData.icon || ""
                        sharp: sheet.page.hdIcons[row.key] || ""
                        name: row.modelData.label || ""
                        device: sheet.page.iconDevice
                        appKey: row.key
                    }
                    Txt {
                        anchors.left: rowIcon.right
                        anchors.leftMargin: 12
                        anchors.right: mark.left
                        anchors.rightMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        role: "body"
                        elide: Text.ElideRight
                        text: row.label
                        Accessible.ignored: true
                    }
                    // Its place in the group.
                    Rectangle {
                        id: mark
                        anchors.right: parent.right
                        anchors.rightMargin: 14
                        anchors.verticalCenter: parent.verticalCenter
                        width: 24; height: 24
                        radius: 12
                        color: row.place >= 0 ? Theme.primary : "transparent"
                        border.width: row.place >= 0 ? 0 : 1
                        border.color: Theme.outlineVariant
                        Txt {
                            anchors.centerIn: parent
                            visible: row.place >= 0
                            role: "caption"
                            color: Theme.graphite ? Theme.surface : Theme.primaryContent
                            text: Format.digits(row.place + 1)
                            Accessible.ignored: true
                        }
                    }
                    HoverHandler { id: rowHover; cursorShape: row.blocked ? Qt.ArrowCursor : Qt.PointingHandCursor }
                    TapHandler { id: rowTap; onTapped: sheet.toggle(row.key) }
                }
            }
        }
    }

    footer: Item {
        anchors.fill: parent
        Button {
            objectName: "groupDelete"
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            visible: sheet.groupId.length > 0
            variant: sheet.confirmDelete ? "danger" : "text"
            size: "sm"
            iconPath: Icons.trash
            text: sheet.confirmDelete ? qsTr("Delete this group") : qsTranslate("DeckPage", "Delete")
            armAfterMs: sheet.confirmDelete ? 500 : 0
            onClicked: {
                if (!sheet.confirmDelete) {
                    sheet.confirmDelete = true
                    return
                }
                Preferences.removeAppGroup(sheet.groupId)
                sheet.close()
            }
        }
        Row {
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: 8
            Button {
                variant: "text"
                text: qsTranslate("DeckPage", "Cancel")
                onClicked: sheet.close()
            }
            Button {
                objectName: "groupSave"
                variant: "fill"
                text: qsTranslate("DeckPage", "Save")
                enabled: sheet.complete
                onClicked: sheet.save()
            }
        }
    }
}
